from base64 import b64encode
from mimetypes import guess_type
from pathlib import Path
from typing import Annotated

import anyio
from fastapi import APIRouter, Depends, Request, Response
from fastapi.responses import FileResponse
from pydantic import StringConstraints

from tanuki.lib.avatars import LAYERS, compose_avatar
from tanuki.lib.dependencies import (
    AccessDep,
    BotRegistryDep,
    CurrentUser,
    IdentityDep,
    OptionalUser,
)
from tanuki.lib.state import CurrentRuntime, Database
from tanuki.plugins.dashboard.errors import AssetNotFoundError, DashboardMissingError
from tanuki.plugins.dashboard.proto import DashboardProtocol
from tanuki.plugins.dashboard.schema import (
    AvatarLayerDetail,
    SignInDetail,
    WorkspaceDetail,
)
from tanuki.plugins.dashboard.service import DashboardService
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
    runtime: CurrentRuntime,
    bots: BotRegistryDep,
    access: AccessDep,
    identities: IdentityDep,
) -> DashboardProtocol:
    return DashboardService(
        db=db,
        models=runtime.models,
        plugins=runtime.plugin_registry,
        bots=bots,
        access=access,
        identities=identities,
    )


DashboardDep = Annotated[DashboardProtocol, Depends(get_dashboard)]


@router.get("/", include_in_schema=False)
async def dashboard_index() -> FileResponse:
    index = DIST / "index.html"
    if not await anyio.Path(index).is_file():
        raise DashboardMissingError()
    return FileResponse(
        index,
        headers={
            "Cache-Control": "no-cache",
            "X-Frame-Options": "DENY",
            "Referrer-Policy": "no-referrer",
            "Content-Security-Policy": (
                "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; "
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


@router.get("/workspace")
async def workspace(
    *,
    request: Request,
    user: OptionalUser,
    dashboard: DashboardDep,
    db: Database,
    runtime: CurrentRuntime,
    response: Response,
) -> WorkspaceDetail | SignInDetail:
    response.headers["Cache-Control"] = "private, no-store"
    if user is None:
        return SignInDetail(oidc="oidc" in runtime.plugin_registry.plugins)

    result = await dashboard.workspace(user=user)
    logout_path = getattr(request.state, "logout_path", None)
    if logout_path:
        result = result.model_copy(update={"logout_path": logout_path})

    await db.commit()
    return result


@router.get("/portrait")
async def portrait_layers(user: CurrentUser) -> tuple[AvatarLayerDetail, ...]:
    return AVATAR_LAYERS


@router.post("/portrait")
async def portrait(user: CurrentUser, avatar: BotAvatar) -> str:
    return b64encode(compose_avatar(avatar=avatar).encode()).decode()
