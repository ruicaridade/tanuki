from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from typing import ClassVar, override

import jwt
from aiohttp import ClientSession, ClientTimeout
from fastapi import Request
from jwt.exceptions import PyJWTError
from pydantic import ValidationError

from tanuki.errors.identity import InvalidCredentialsError
from tanuki.lib.context import PluginContext
from tanuki.plugin.roles import IdentitySource
from tanuki.plugins.identity.cloudflare_access.keys import AccessKeys
from tanuki.plugins.identity.cloudflare_access.schema import AccessApplication, AccessClaims, AccessHeader
from tanuki.schema.identity import VerifiedIdentity


class CloudflareAccessPlugin(IdentitySource):
    name: ClassVar[str] = "cloudflare_access"

    def __init__(self, application: AccessApplication) -> None:
        self.application = application

    @asynccontextmanager
    @override
    async def lifespan(self, tanuki: PluginContext) -> AsyncGenerator[AccessKeys]:
        async with ClientSession(timeout=ClientTimeout(total=5), raise_for_status=True) as session:
            yield AccessKeys(session=session, issuer=self.application.issuer)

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
            key = await self.tanuki.resources.get(kind=AccessKeys).find(key_id=header.kid)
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
