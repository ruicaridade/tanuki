from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from typing import ClassVar, override

from aiohttp import ClientSession, ClientTimeout
from fastapi import APIRouter, Request

from tanuki.lib.context import PluginContext
from tanuki.plugin.roles import IdentitySource
from tanuki.plugins.identity.oidc.router import BROWSER_PATH, router
from tanuki.plugins.identity.oidc.service import PLUGIN_NAME, OidcVerifier, read_bearer
from tanuki.plugins.identity.oidc.settings import OidcSettings
from tanuki.schema.identity import VerifiedIdentity

AUTHORIZATION_HEADER = "Authorization"


class OidcPlugin(IdentitySource):
    name: ClassVar[str] = PLUGIN_NAME
    browser_sign_in = BROWSER_PATH

    @override
    def routers(self) -> list[APIRouter]:
        return [router]

    @asynccontextmanager
    @override
    async def lifespan(self, tanuki: PluginContext) -> AsyncGenerator[OidcVerifier]:
        settings = OidcSettings()

        async with ClientSession(timeout=ClientTimeout(total=settings.request_timeout)) as session:
            yield OidcVerifier(session=session, settings=settings)

    @override
    async def identify(self, request: Request) -> VerifiedIdentity | None:
        token = read_bearer(authorization=request.headers.get(AUTHORIZATION_HEADER))

        if token is None:
            return None

        return await self.tanuki.resources.get(kind=OidcVerifier).identify(token=token)
