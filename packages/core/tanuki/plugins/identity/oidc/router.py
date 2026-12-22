from typing import Annotated

from fastapi import APIRouter, Depends

from tanuki.plugin.resources import resource
from tanuki.plugins.identity.oidc.schema import BrowserSignIn
from tanuki.plugins.identity.oidc.service import OidcVerifier

BROWSER_PATH = "/browser"

router = APIRouter(tags=["oidc"])

OidcVerifierDep = Annotated[OidcVerifier, Depends(resource(kind=OidcVerifier))]


@router.get(BROWSER_PATH)
async def browser_sign_in(verifier: OidcVerifierDep) -> BrowserSignIn | None:
    settings = verifier.settings
    if settings.browser_client_id is None:
        return None

    return BrowserSignIn(
        issuer=settings.issuer, client_id=settings.browser_client_id, audience=settings.audience
    )
