from collections.abc import Callable

from fastapi import APIRouter

from tanuki.plugins.identity.oidc.schema import BrowserSignIn
from tanuki.plugins.identity.oidc.settings import OidcSettings


def create_router(settings: Callable[[], OidcSettings | None]) -> APIRouter:
    router = APIRouter(tags=["oidc"])

    @router.get("/browser")
    async def browser_sign_in() -> BrowserSignIn | None:
        options = settings()
        if options is None or options.browser_client_id is None:
            return None

        return BrowserSignIn(
            issuer=options.issuer, client_id=options.browser_client_id, audience=options.audience
        )

    return router
