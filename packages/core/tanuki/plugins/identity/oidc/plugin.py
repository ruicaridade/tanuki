from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from typing import ClassVar, override

from aiohttp import ClientSession, ClientTimeout
from fastapi import APIRouter, Request

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.plugin import IdentitySource
from tanuki.lib.runtime import TanukiRuntime
from tanuki.plugins.identity.oidc.router import create_router
from tanuki.plugins.identity.oidc.service import PLUGIN_NAME, OidcVerifier, read_bearer
from tanuki.plugins.identity.oidc.settings import OidcSettings
from tanuki.schema.identity import VerifiedIdentity

AUTHORIZATION_HEADER = "Authorization"


class OidcPlugin(IdentitySource):
    name: ClassVar[str] = PLUGIN_NAME
    verifier: OidcVerifier | None = None

    @override
    def routers(self) -> list[APIRouter]:
        return [create_router(settings=lambda: self.verifier.settings if self.verifier else None)]

    @asynccontextmanager
    @override
    async def lifespan(self, runtime: TanukiRuntime) -> AsyncGenerator[None]:
        settings = OidcSettings()

        async with ClientSession(timeout=ClientTimeout(total=settings.request_timeout)) as session:
            self.verifier = OidcVerifier(session=session, settings=settings)

            try:
                yield
            finally:
                self.verifier = None

    @override
    async def identify(self, request: Request) -> VerifiedIdentity | None:
        if self.verifier is None:
            raise PluginRegistrationError(f"plugin {self.name!r} hasn't started")

        token = read_bearer(authorization=request.headers.get(AUTHORIZATION_HEADER))

        if token is None:
            return None

        return await self.verifier.identify(token=token)
