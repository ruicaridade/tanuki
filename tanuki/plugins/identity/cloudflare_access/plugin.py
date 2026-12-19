from asyncio import Lock
from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from time import monotonic
from typing import ClassVar, override

import jwt
from aiohttp import ClientError, ClientSession, ClientTimeout
from fastapi import Request
from jwt import PyJWK, PyJWKSet
from jwt.exceptions import PyJWTError
from pydantic import ValidationError

from tanuki.errors.identity import InvalidCredentialsError
from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.plugin import IdentitySource
from tanuki.lib.runtime import TanukiRuntime
from tanuki.plugins.identity.cloudflare_access.errors import SigningKeysUnavailableError
from tanuki.plugins.identity.cloudflare_access.schema import AccessApplication, AccessClaims, AccessHeader
from tanuki.schema.identity import VerifiedIdentity

KEY_LIFETIME = 3600
REFRESH_INTERVAL = 10


class CloudflareAccessPlugin(IdentitySource):
    name: ClassVar[str] = "cloudflare_access"

    def __init__(self, application: AccessApplication) -> None:
        self.application = application
        self.session: ClientSession | None = None
        self.lock = Lock()
        self.keys: dict[str, PyJWK] = {}
        self.expires_at = 0.0
        self.refresh_after = 0.0

    @asynccontextmanager
    @override
    async def lifespan(self, runtime: TanukiRuntime) -> AsyncGenerator[None]:
        async with ClientSession(timeout=ClientTimeout(total=5), raise_for_status=True) as session:
            self.session = session
            try:
                yield
            finally:
                self.session = None

    @override
    async def identify(self, request: Request) -> VerifiedIdentity | None:
        assertions = request.headers.getlist("cf-access-jwt-assertion")
        if request.url.hostname != self.application.hostname:
            if assertions:
                raise InvalidCredentialsError(reason="unexpected Access host")
            return None

        if len(assertions) != 1 or "authorization" in request.headers:
            raise InvalidCredentialsError(reason="expected only an Access assertion")

        if (
            request.method not in {"GET", "HEAD"}
            and request.headers.get("origin") != f"https://{self.application.hostname}"
        ):
            raise InvalidCredentialsError(reason="expected a same-origin request")

        claims = await self._verify(token=assertions[0])
        request.state.logout_path = "/cdn-cgi/access/logout"

        return VerifiedIdentity(plugin=self.name, external_id=claims.sub, email=claims.email)

    async def _verify(self, token: str) -> AccessClaims:
        try:
            header = AccessHeader.model_validate(jwt.get_unverified_header(token))
            key = await self._key(key_id=header.kid)
            payload = jwt.decode(
                jwt=token,
                key=key,
                algorithms=["RS256"],
                audience=self.application.audience,
                issuer=self.application.issuer,
                options={"require": ["iss", "aud", "exp", "iat", "sub"]},
            )
            return AccessClaims.model_validate(payload)
        except (PyJWTError, ValidationError, TypeError, ValueError) as error:
            raise InvalidCredentialsError(reason="invalid Access assertion") from error

    async def _key(self, key_id: str) -> PyJWK:
        async with self.lock:
            now = monotonic()
            if now >= self.refresh_after and (now >= self.expires_at or key_id not in self.keys):
                self.refresh_after = now + REFRESH_INTERVAL
                self.keys = await self._fetch_keys()
                self.expires_at = now + KEY_LIFETIME

            if now >= self.expires_at:
                raise SigningKeysUnavailableError()

            key = self.keys.get(key_id)
            if key is None:
                raise InvalidCredentialsError(reason="unknown Access signing key")
            return key

    async def _fetch_keys(self) -> dict[str, PyJWK]:
        if self.session is None:
            raise PluginRegistrationError("Cloudflare Access hasn't started")

        try:
            async with self.session.get(
                f"{self.application.issuer}/cdn-cgi/access/certs", allow_redirects=False
            ) as response:
                keys = PyJWKSet.from_json(await response.text())
        except (ClientError, TimeoutError, ValueError, PyJWTError) as error:
            raise SigningKeysUnavailableError() from error

        return {key.key_id: key for key in keys.keys if isinstance(key.key_id, str)}
