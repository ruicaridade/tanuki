import logging
import re
from datetime import timedelta
from typing import Any, Literal, override

import httpx2
import jwt
from pydantic import BaseModel, SecretStr, TypeAdapter, ValidationError

from tanuki.lib.clock import utc_now
from tanuki.lib.failures import WriteFailures
from tanuki.plugin.integration import ActiveConnection
from tanuki.plugins.integrations.github.errors import (
    GithubApiError,
    GithubCredentialError,
    GithubInstallationNotFoundError,
    GithubRefusedError,
    GithubUnavailableError,
)
from tanuki.plugins.integrations.github.schema import (
    GithubAccessToken,
    GithubAppConversion,
    GithubBotSettings,
    GithubConnectionSettings,
    GithubCredential,
    GithubInstallation,
    GithubPayload,
    GithubTokenRequest,
)

type GithubConnection = ActiveConnection[GithubCredential, GithubConnectionSettings, GithubBotSettings]
type Method = Literal["GET", "POST", "PATCH", "PUT", "DELETE"]

FAILURES = WriteFailures(
    uncertain=GithubApiError, unavailable=GithubUnavailableError, refused=GithubRefusedError
)
API_VERSION = "2022-11-28"
ACCEPT = "application/vnd.github+json"
NOT_FOUND = 404
ISSUE_ACTION = "issue an installation token"
JWT_BACKDATE = timedelta(seconds=60)
JWT_LIFETIME = timedelta(minutes=9)
JWT_ALGORITHM = "RS256"
INSTALLATIONS_PAGE = 100
INSTALLATIONS = TypeAdapter(list[GithubInstallation])
HTTP_LOGGER = "httpx2"
MANIFEST_CODE = re.compile(r"(/app-manifests/)[^/?#\s]+")
REDACTED = r"\1[redacted]"


class GithubErrorBody(GithubPayload):
    message: str = "no reason given"


class ManifestCodeFilter(logging.Filter):
    @override
    def filter(self, record: logging.LogRecord) -> bool:
        if isinstance(record.msg, str):
            record.msg = hide_code(text=record.msg)

        if isinstance(record.args, tuple):
            record.args = tuple(_hidden(value=argument) for argument in record.args)

        return True


def hide_code(text: str) -> str:
    return MANIFEST_CODE.sub(REDACTED, text)


class GithubApi:
    def __init__(
        self, *, client: httpx2.AsyncClient, api_url: str, graphql_url: str, margin: timedelta
    ) -> None:
        self.client = client
        self.api_url = api_url.rstrip("/")
        self.graphql_url = graphql_url
        self.margin = margin
        self.installations: dict[tuple[str, int, str], int] = {}
        self.tokens: dict[tuple[str, int, str, str], GithubAccessToken] = {}

    async def convert_manifest(self, code: str) -> GithubAppConversion:
        response = await self._send(
            action="create the GitHub App",
            method="POST",
            url=f"{self.api_url}/app-manifests/{code}/conversions",
        )
        return _parse(action="create the GitHub App", model=GithubAppConversion, response=response)

    async def installation_token(
        self, connection: GithubConnection, request: GithubTokenRequest
    ) -> SecretStr:
        key = (*_installation_key(connection=connection), request.model_dump_json(exclude_none=True))
        cached = self.tokens.get(key)

        if cached is not None and cached.expires_at - self.margin > utc_now():
            return cached.token

        try:
            issued = await self._issue(connection=connection, request=request)
        except GithubApiError as error:
            if error.status_code != NOT_FOUND or not self._forget(connection=connection):
                raise

            issued = await self._issue(connection=connection, request=request)

        self.tokens[key] = issued
        return issued.token

    async def rest[Payload: GithubPayload](
        self,
        *,
        action: str,
        method: Method,
        path: str,
        token: SecretStr,
        model: type[Payload],
        body: BaseModel | None = None,
    ) -> Payload:
        response = await self._send(
            action=action, method=method, url=f"{self.api_url}{path}", token=token, body=body
        )
        return _parse(action=action, model=model, response=response)

    async def graphql[Payload: GithubPayload](
        self, *, action: str, token: SecretStr, model: type[Payload], body: BaseModel
    ) -> Payload:
        response = await self._send(
            action=action, method="POST", url=self.graphql_url, token=token, body=body
        )
        return _parse(action=action, model=model, response=response)

    async def _issue(self, connection: GithubConnection, request: GithubTokenRequest) -> GithubAccessToken:
        installation_id = await self._installation(connection=connection)
        response = await self._send(
            action=ISSUE_ACTION,
            method="POST",
            url=f"{self.api_url}/app/installations/{installation_id}/access_tokens",
            token=SecretStr(_app_jwt(credential=connection.credential)),
            body=request,
        )
        return _parse(action=ISSUE_ACTION, model=GithubAccessToken, response=response)

    def _forget(self, connection: GithubConnection) -> bool:
        key = _installation_key(connection=connection)
        known = self.installations.pop(key, None) is not None

        for token_key in [held for held in self.tokens if held[:3] == key]:
            del self.tokens[token_key]

        return known

    async def _installation(self, connection: GithubConnection) -> int:
        owner = connection.settings.owner
        key = _installation_key(connection=connection)

        if key in self.installations:
            return self.installations[key]

        found = await self.find_installation(credential=connection.credential, owner=owner)
        self.installations[key] = found
        return found

    async def find_installation(self, credential: GithubCredential, owner: str) -> int:
        response = await self._send(
            action="list the app's installations",
            method="GET",
            url=f"{self.api_url}/app/installations?per_page={INSTALLATIONS_PAGE}",
            token=SecretStr(_app_jwt(credential=credential)),
        )

        try:
            installations = INSTALLATIONS.validate_json(response.content)
        except ValidationError as error:
            raise GithubApiError(
                action="list the app's installations", status_code=response.status_code, reason=str(error)
            ) from error

        found = next(
            (
                installation.id
                for installation in installations
                if installation.account is not None and installation.account.login.lower() == owner.lower()
            ),
            None,
        )

        if found is None:
            raise GithubInstallationNotFoundError(owner=owner)

        return found

    async def _send(
        self,
        *,
        action: str,
        method: Method,
        url: str,
        token: SecretStr | None = None,
        body: BaseModel | None = None,
    ) -> httpx2.Response:
        headers = {"Accept": ACCEPT, "X-GitHub-Api-Version": API_VERSION}

        if body is not None:
            headers["Content-Type"] = "application/json"

        if token is not None:
            headers["Authorization"] = f"Bearer {token.get_secret_value()}"

        try:
            response = await self.client.request(
                method=method,
                url=url,
                headers=headers,
                content=None if body is None else body.model_dump_json(by_alias=True, exclude_none=True),
            )
        except httpx2.HTTPError as error:
            raise FAILURES.unanswered(error=error)(
                action=action, status_code=0, reason=hide_code(text=str(error)) or type(error).__name__
            ) from error

        if response.is_error:
            raise FAILURES.answered(response=response)(
                action=action, status_code=response.status_code, reason=_reason(response=response)
            )

        return response


def _hidden(value: Any) -> Any:
    if not isinstance(value, str | httpx2.URL):
        return value

    text = str(value)
    redacted = hide_code(text=text)

    return value if redacted == text else redacted


def _installation_key(connection: GithubConnection) -> tuple[str, int, str]:
    return (str(connection.id), connection.credential.app_id, connection.settings.owner.lower())


def _app_jwt(credential: GithubCredential) -> str:
    now = utc_now()

    try:
        return jwt.encode(
            payload={
                "iat": int((now - JWT_BACKDATE).timestamp()),
                "exp": int((now + JWT_LIFETIME).timestamp()),
                "iss": str(credential.app_id),
            },
            key=credential.private_key.get_secret_value(),
            algorithm=JWT_ALGORITHM,
        )
    except (jwt.PyJWTError, ValueError, TypeError) as error:
        raise GithubCredentialError from error


def _parse[Payload: GithubPayload](action: str, model: type[Payload], response: httpx2.Response) -> Payload:
    try:
        return model.model_validate_json(response.content)
    except ValidationError as error:
        raise GithubApiError(
            action=action, status_code=response.status_code, reason=hide_code(text=str(error))
        ) from error


def _reason(response: httpx2.Response) -> str:
    try:
        return GithubErrorBody.model_validate_json(response.content).message
    except ValidationError:
        return response.reason_phrase or "no reason given"
