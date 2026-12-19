from dataclasses import dataclass
from datetime import datetime, timedelta
from urllib.parse import urlencode
from uuid import UUID

import httpx2
import jwt
from pydantic import SecretStr, ValidationError

from tanuki.lib.clock import utc_now
from tanuki.plugins.integrations.google_drive.api import GoogleApiToken, GoogleApiTokenError
from tanuki.plugins.integrations.google_drive.errors import GoogleDriveCredentialError, GoogleDriveTokenError
from tanuki.plugins.integrations.google_drive.schema import GoogleDriveCredential

JWT_ALGORITHM = "RS256"
JWT_LIFETIME = timedelta(hours=1)
GRANT_TYPE = "urn:ietf:params:oauth:grant-type:jwt-bearer"
FORM_HEADERS = {"Content-Type": "application/x-www-form-urlencoded"}

type TokenKey = tuple[UUID, str, str | None, str]


@dataclass(frozen=True)
class GoogleServiceAccount:
    connection_id: UUID
    credential: GoogleDriveCredential
    subject: str | None
    scope: str


@dataclass(frozen=True)
class GoogleAccessToken:
    token: SecretStr
    expires_at: datetime


class GoogleTokens:
    def __init__(self, token_url: str, margin: timedelta) -> None:
        self.token_url = token_url
        self.margin = margin
        self.cache: dict[TokenKey, GoogleAccessToken] = {}

    async def token(self, http: httpx2.AsyncClient, account: GoogleServiceAccount) -> SecretStr:
        key = (
            account.connection_id,
            account.credential.private_key_id,
            account.subject,
            account.scope,
        )
        cached = self.cache.get(key)

        if cached is not None and cached.expires_at - self.margin > utc_now():
            return cached.token

        issued = await self._issue(http=http, account=account)
        self.cache[key] = issued
        return issued.token

    async def _issue(self, http: httpx2.AsyncClient, account: GoogleServiceAccount) -> GoogleAccessToken:
        issued_at = utc_now()
        form = urlencode({"grant_type": GRANT_TYPE, "assertion": self._assertion(account=account)})

        try:
            response = await http.request(
                method="POST", url=self.token_url, content=form, headers=FORM_HEADERS
            )
        except httpx2.HTTPError as error:
            raise GoogleDriveTokenError(reason=f"couldn't reach Google ({type(error).__name__})") from error

        if not response.is_success:
            raise GoogleDriveTokenError(reason=_reason(response=response))

        try:
            parsed = GoogleApiToken.model_validate_json(response.content)
        except ValidationError as error:
            raise GoogleDriveTokenError(reason="Google sent an unexpected response") from error

        return GoogleAccessToken(
            token=parsed.access_token, expires_at=issued_at + timedelta(seconds=parsed.expires_in)
        )

    def _assertion(self, account: GoogleServiceAccount) -> str:
        now = utc_now()
        claims: dict[str, str | int] = {
            "iss": account.credential.client_email,
            "scope": account.scope,
            "aud": self.token_url,
            "iat": int(now.timestamp()),
            "exp": int((now + JWT_LIFETIME).timestamp()),
        }

        if account.subject is not None:
            claims["sub"] = account.subject

        try:
            return jwt.encode(
                payload=claims,
                key=account.credential.private_key.get_secret_value(),
                algorithm=JWT_ALGORITHM,
                headers={"kid": account.credential.private_key_id},
            )
        except (jwt.PyJWTError, ValueError, TypeError) as error:
            raise GoogleDriveCredentialError from error


def _reason(response: httpx2.Response) -> str:
    try:
        parsed = GoogleApiTokenError.model_validate_json(response.content)
    except ValidationError:
        return f"{response.status_code} {response.reason_phrase}".strip()

    return parsed.error_description or parsed.error or str(response.status_code)
