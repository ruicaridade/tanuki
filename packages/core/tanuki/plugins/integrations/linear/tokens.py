import asyncio
import hashlib
from collections.abc import AsyncGenerator
from dataclasses import dataclass
from datetime import datetime, timedelta
from typing import override
from uuid import UUID

import httpx2
from pydantic import SecretStr, ValidationError

from tanuki.lib.clock import utc_now
from tanuki.plugins.integrations.linear.errors import LinearAuthError
from tanuki.plugins.integrations.linear.schema import LinearOauthError, LinearTokenGrant

GRANT_URL = "https://api.linear.app/oauth/token"
CLIENT_CREDENTIALS = "client_credentials"
REFRESH_MARGIN = timedelta(hours=1)


@dataclass(frozen=True)
class CachedToken:
    fingerprint: str
    value: SecretStr
    expires_at: datetime


@dataclass(frozen=True)
class LinearApp:
    client_id: str
    client_secret: SecretStr


class LinearTokens:
    def __init__(self, client: httpx2.AsyncClient) -> None:
        self.client = client
        self.cache: dict[UUID, CachedToken] = {}
        self.locks: dict[UUID, asyncio.Lock] = {}

    def access(self, connection_id: UUID, connection: str, app: LinearApp, scopes: str) -> LinearAccess:
        return LinearAccess(
            tokens=self, connection_id=connection_id, connection=connection, app=app, scopes=scopes
        )

    async def token(self, connection_id: UUID, connection: str, app: LinearApp, scopes: str) -> SecretStr:
        fingerprint = _fingerprint(app=app, scopes=scopes)
        lock = self.locks.setdefault(connection_id, asyncio.Lock())

        async with lock:
            cached = self.cache.get(connection_id)

            if (
                cached is not None
                and cached.fingerprint == fingerprint
                and cached.expires_at - REFRESH_MARGIN > utc_now()
            ):
                return cached.value

            grant = await self._mint(connection=connection, app=app, scopes=scopes)
            self.cache[connection_id] = CachedToken(
                fingerprint=fingerprint,
                value=grant.access_token,
                expires_at=utc_now() + timedelta(seconds=grant.expires_in),
            )
            return grant.access_token

    def forget(self, connection_id: UUID, token: SecretStr) -> None:
        cached = self.cache.get(connection_id)

        if cached is not None and cached.value.get_secret_value() == token.get_secret_value():
            del self.cache[connection_id]

    async def _mint(self, connection: str, app: LinearApp, scopes: str) -> LinearTokenGrant:
        try:
            response = await self.client.post(
                GRANT_URL,
                data={"grant_type": CLIENT_CREDENTIALS, "scope": scopes},
                auth=httpx2.BasicAuth(username=app.client_id, password=app.client_secret.get_secret_value()),
            )
        except httpx2.HTTPError as error:
            raise LinearAuthError(connection=connection, reason=type(error).__name__) from error

        if response.status_code != httpx2.codes.OK:
            raise LinearAuthError(connection=connection, reason=_refusal(response=response))

        try:
            return LinearTokenGrant.model_validate_json(response.content)
        except ValidationError as error:
            raise LinearAuthError(connection=connection, reason="the token response was malformed") from error


@dataclass(frozen=True)
class LinearAccess:
    tokens: LinearTokens
    connection_id: UUID
    connection: str
    app: LinearApp
    scopes: str

    async def token(self) -> SecretStr:
        return await self.tokens.token(
            connection_id=self.connection_id,
            connection=self.connection,
            app=self.app,
            scopes=self.scopes,
        )

    def forget(self, token: SecretStr) -> None:
        self.tokens.forget(connection_id=self.connection_id, token=token)


def _fingerprint(app: LinearApp, scopes: str) -> str:
    material = "\n".join((app.client_id, app.client_secret.get_secret_value(), scopes))
    return hashlib.sha256(material.encode()).hexdigest()


def _refusal(response: httpx2.Response) -> str:
    try:
        refusal = LinearOauthError.model_validate_json(response.content)
    except ValidationError:
        return f"HTTP {response.status_code}"

    return refusal.error_description or refusal.error


class LinearBearer(httpx2.Auth):
    def __init__(self, access: LinearAccess) -> None:
        self.access = access

    @override
    async def async_auth_flow(
        self, request: httpx2.Request
    ) -> AsyncGenerator[httpx2.Request, httpx2.Response]:
        token = await self.access.token()
        request.headers["Authorization"] = f"Bearer {token.get_secret_value()}"
        response = yield request

        if response.status_code != httpx2.codes.UNAUTHORIZED:
            return

        self.access.forget(token=token)
        token = await self.access.token()
        request.headers["Authorization"] = f"Bearer {token.get_secret_value()}"
        yield request
