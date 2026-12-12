from base64 import b64encode
from mimetypes import guess_type
from pathlib import Path
from typing import Annotated
from uuid import UUID

import anyio
from fastapi import APIRouter, Depends, Query, Request, Response, status
from fastapi.responses import FileResponse
from pydantic import StringConstraints

from tanuki.lib.avatars import compose_avatar
from tanuki.lib.dependencies import (
    AccessDep,
    BotRegistryDep,
    CurrentUser,
    EditableBot,
    IdentityDep,
    OptionalUser,
    SubscriptionDep,
)
from tanuki.lib.state import CurrentRuntime, Database, EventSinkDep
from tanuki.plugins.dashboard.errors import AssetNotFoundError, DashboardMissingError
from tanuki.plugins.dashboard.proto import DashboardProtocol
from tanuki.plugins.dashboard.schema import (
    EventListItem,
    NotificationListItem,
    SignInDetail,
    TurnListItem,
    WorkflowCreate,
    WorkflowDetail,
    WorkspaceDetail,
)
from tanuki.plugins.dashboard.service import DashboardService
from tanuki.schema.avatar import BotAvatar

DIST = Path(__file__).parent / "dist"
router = APIRouter(tags=["dashboard"])


async def get_dashboard(
    *,
    db: Database,
    runtime: CurrentRuntime,
    events: EventSinkDep,
    bots: BotRegistryDep,
    access: AccessDep,
    identities: IdentityDep,
    subscriptions: SubscriptionDep,
) -> DashboardProtocol:
    return DashboardService(
        db=db,
        models=runtime.models,
        plugins=runtime.plugin_registry,
        sink=events,
        bots=bots,
        access=access,
        identities=identities,
        subscriptions=subscriptions,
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
    user: OptionalUser, dashboard: DashboardDep, db: Database, runtime: CurrentRuntime, response: Response
) -> WorkspaceDetail | SignInDetail:
    response.headers["Cache-Control"] = "private, no-store"
    if user is None:
        return SignInDetail(oidc="oidc" in runtime.plugin_registry.plugins)

    result = await dashboard.workspace(user=user)
    await db.commit()
    return result


@router.post("/portrait")
async def portrait(user: CurrentUser, avatar: BotAvatar) -> str:
    return b64encode(compose_avatar(avatar=avatar).encode()).decode()


@router.get("/workflows")
async def workflows(user: CurrentUser, dashboard: DashboardDep) -> list[WorkflowDetail]:
    return await dashboard.workflows(user=user)


@router.post("/bots/{name}/workflows", status_code=status.HTTP_201_CREATED)
async def save_workflow(
    user: CurrentUser, bot: EditableBot, draft: WorkflowCreate, dashboard: DashboardDep, db: Database
) -> WorkflowDetail:
    saved = await dashboard.save(bot=bot, user=user, draft=draft)
    await db.commit()
    return saved


@router.get("/turns")
async def turns(
    user: CurrentUser,
    dashboard: DashboardDep,
    bot_id: UUID | None = None,
    before: UUID | None = None,
    conversation: Annotated[str | None, Query(max_length=512)] = None,
) -> list[TurnListItem]:
    return await dashboard.turns(user=user, bot_id=bot_id, before=before, conversation=conversation)


@router.get("/events")
async def events(
    user: CurrentUser, dashboard: DashboardDep, bot_id: UUID | None = None, before: UUID | None = None
) -> list[EventListItem]:
    return await dashboard.events(user=user, bot_id=bot_id, before=before)


@router.get("/notifications")
async def notifications(user: CurrentUser, dashboard: DashboardDep) -> list[NotificationListItem]:
    return await dashboard.notifications(user=user)
