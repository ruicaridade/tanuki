from base64 import b64encode
from collections.abc import Mapping
from mimetypes import guess_type
from pathlib import Path
from secrets import token_urlsafe
from typing import Annotated

import anyio
from fastapi import APIRouter, Depends, Request, Response
from fastapi.responses import FileResponse, HTMLResponse
from pydantic import StringConstraints

from tanuki.lib.avatars import LAYERS, compose_avatar
from tanuki.lib.context import PluginContext
from tanuki.lib.dependencies import (
    AccessDep,
    BotRegistryDep,
    CurrentUser,
    IdentityDep,
    OptionalUser,
)
from tanuki.lib.state import Database, PluginContextDep
from tanuki.plugins.interfaces.dashboard.assets import Bundle
from tanuki.plugins.interfaces.dashboard.errors import AssetNotFoundError, DashboardMissingError
from tanuki.plugins.interfaces.dashboard.schema import (
    AvatarLayerDetail,
    SignInDetail,
    WorkspaceDetail,
)
from tanuki.plugins.interfaces.dashboard.service import DashboardService
from tanuki.schema.avatar import BotAvatar

DIST = Path(__file__).parent / "dist"
AVATAR_LAYERS = tuple(
    AvatarLayerDetail(
        name=name,
        options={key: b64encode(svg.encode()).decode() for key, svg in options.items()},
    )
    for name, options in LAYERS.items()
)
router = APIRouter(tags=["dashboard"])


async def get_dashboard(
    *,
    db: Database,
    tanuki: PluginContextDep,
    bots: BotRegistryDep,
    access: AccessDep,
    identities: IdentityDep,
) -> DashboardService:
    return DashboardService(
        db=db,
        models=tanuki.models,
        plugins=tanuki.plugin_registry,
        bots=bots,
        access=access,
        identities=identities,
    )


DashboardDep = Annotated[DashboardService, Depends(get_dashboard)]


@router.get("/", include_in_schema=False)
async def dashboard_index() -> HTMLResponse:
    index = DIST / "index.html"
    if not await anyio.Path(index).is_file():
        raise DashboardMissingError()
    nonce = token_urlsafe(24)
    html = await anyio.Path(index).read_text(encoding="utf-8")
    return HTMLResponse(
        content=html.replace("TANUKI_IMPORT_NONCE", nonce),
        headers={
            "Cache-Control": "no-cache",
            "X-Frame-Options": "DENY",
            "Referrer-Policy": "no-referrer",
            "Content-Security-Policy": (
                f"default-src 'self'; script-src 'self' 'nonce-{nonce}'; style-src 'self' 'unsafe-inline'; "
                "img-src 'self' data:; connect-src 'self' https:; object-src 'none'; "
                "frame-ancestors 'none'; base-uri 'none'"
            ),
        },
    )


@router.get("/assets/{asset}", include_in_schema=False)
async def dashboard_asset(
    request: Request,
    asset: Annotated[str, StringConstraints(pattern=r"^[a-zA-Z0-9_-][a-zA-Z0-9_.-]*$")],
) -> FileResponse:
    path = DIST / "assets" / asset
    if not await anyio.Path(path).is_file():
        raise AssetNotFoundError()
    headers = {"Cache-Control": "public, max-age=31536000, immutable", "Vary": "Accept-Encoding"}
    if "br" in (value.strip() for value in request.headers.get("accept-encoding", "").split(",")):
        compressed = path.with_name(f"{asset}.br")
        if await anyio.Path(compressed).is_file():
            headers["Content-Encoding"] = "br"
            return FileResponse(compressed, media_type=guess_type(asset)[0], headers=headers)
    return FileResponse(path, headers=headers)


def extension_routes(*, bundles: Mapping[str, Bundle]) -> APIRouter:
    routes = APIRouter(tags=["dashboard"])

    @routes.get("/extensions/{name}/{version}/{asset}", include_in_schema=False)
    async def extension_asset(name: str, version: str, asset: str) -> FileResponse:
        bundle = bundles.get(name)
        if not bundle or asset not in bundle.files or bundle.version != version:
            raise AssetNotFoundError()

        return FileResponse(
            path=bundle.directory / asset,
            headers={
                "Cache-Control": "public, max-age=31536000, immutable",
                "X-Content-Type-Options": "nosniff",
            },
        )

    @routes.get("/sign-in")
    async def sign_in(tanuki: PluginContextDep) -> SignInDetail:
        return _sign_in(tanuki=tanuki)

    @routes.get("/workspace")
    async def workspace(
        *,
        request: Request,
        user: OptionalUser,
        dashboard: DashboardDep,
        db: Database,
        tanuki: PluginContextDep,
        response: Response,
    ) -> WorkspaceDetail | SignInDetail:
        response.headers["Cache-Control"] = "private, no-store"
        if user is None:
            return _sign_in(tanuki=tanuki)

        result = await dashboard.workspace(user=user)
        extensions = tuple(
            bundle.detail for bundle in bundles.values() if not bundle.admin_only or result.user.admin
        )
        logout_path = getattr(request.state, "logout_path", None)
        result = result.model_copy(update={"logout_path": logout_path, "extensions": extensions})

        await db.commit()
        return result

    return routes


@router.get("/portrait")
async def portrait_layers(user: CurrentUser) -> tuple[AvatarLayerDetail, ...]:
    return AVATAR_LAYERS


@router.post("/portrait")
async def portrait(user: CurrentUser, avatar: BotAvatar) -> str:
    return b64encode(compose_avatar(avatar=avatar).encode()).decode()


def _sign_in(tanuki: PluginContext) -> SignInDetail:
    paths = (
        f"/plugins/{source.name}{source.browser_sign_in}"
        for source in tanuki.plugin_registry.identity_sources
        if source.browser_sign_in is not None
    )
    return SignInDetail(sign_in_path=next(paths, None))
