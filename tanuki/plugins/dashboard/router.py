from base64 import b64encode
from mimetypes import guess_type
from pathlib import Path
from typing import Annotated
from uuid import UUID

import anyio
from fastapi import APIRouter, Depends, Request, Response, status
from fastapi.responses import FileResponse
from pydantic import StringConstraints

from tanuki.errors.bot import BuiltinBotError
from tanuki.errors.skill import SkillFileBinaryError, SkillTooLargeError
from tanuki.lib.avatars import LAYERS, compose_avatar
from tanuki.lib.dependencies import (
    AccessDep,
    BotConversationDep,
    BotRegistryDep,
    CurrentUser,
    EditableBot,
    IdentityDep,
    OptionalUser,
    SkillDep,
    SubscriptionDep,
    UsableBot,
)
from tanuki.lib.skills import ARCHIVE_LIMIT, SKILL_FILE_LIMIT
from tanuki.lib.state import CurrentRuntime, Database, EventSinkDep
from tanuki.plugins.dashboard.chat import ChatService
from tanuki.plugins.dashboard.errors import AssetNotFoundError, DashboardMissingError
from tanuki.plugins.dashboard.proto import ChatProtocol, DashboardProtocol
from tanuki.plugins.dashboard.schema import (
    AvatarLayerDetail,
    ChatMessageCreate,
    EventListItem,
    NotificationListItem,
    SignInDetail,
    SkillFileDetail,
    SkillFileUpdate,
    ThreadDetail,
    ThreadListItem,
    ThreadPatch,
    TurnListItem,
    UsageDays,
    UsageDetail,
    WorkflowCreate,
    WorkflowDetail,
    WorkspaceDetail,
)
from tanuki.plugins.dashboard.service import DashboardService
from tanuki.schema.avatar import BotAvatar
from tanuki.schema.skill import BotSkillDetail, SkillName, SkillPath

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


@router.get("/bots/{name}/skills/{skill}/file")
async def read_skill_file(
    bot: EditableBot, skill: SkillName, path: SkillPath, skills: SkillDep, response: Response
) -> SkillFileDetail:
    if bot.builtin:
        raise BuiltinBotError(name=bot.name)

    file = await skills.read_file(bot=bot, name=skill, path=path)
    try:
        text = file.content.decode()
    except UnicodeDecodeError as error:
        raise SkillFileBinaryError(name=skill, path=path) from error

    if "\x00" in text:
        raise SkillFileBinaryError(name=skill, path=path)

    response.headers["Cache-Control"] = "private, no-store"
    return SkillFileDetail(text=text, version=file.updated_at)


@router.put("/bots/{name}/skills/{skill}/file", max_body_size=ARCHIVE_LIMIT)
async def update_skill_file(
    *,
    bot: EditableBot,
    skill: SkillName,
    path: SkillPath,
    changes: SkillFileUpdate,
    user: CurrentUser,
    skills: SkillDep,
    db: Database,
) -> BotSkillDetail:
    content = changes.text.encode()
    if len(content) > SKILL_FILE_LIMIT:
        raise SkillTooLargeError(reason="Skill files must be 5 MB or smaller.")

    if "\x00" in changes.text:
        raise SkillFileBinaryError(name=skill, path=path)

    saved = await skills.write_file(
        bot=bot, name=skill, path=path, content=content, user_id=user.id, expected_version=changes.version
    )
    await db.commit()
    return BotSkillDetail.model_validate(saved)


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


@router.delete("/bots/{name}/drafts/{draft_id}", status_code=status.HTTP_204_NO_CONTENT)
async def discard_draft(
    user: CurrentUser, bot: EditableBot, draft_id: UUID, dashboard: DashboardDep, db: Database
) -> Response:
    await dashboard.discard(bot=bot, user=user, draft_id=draft_id)
    await db.commit()
    return Response(status_code=status.HTTP_204_NO_CONTENT)


@router.get("/usage")
async def usage(
    user: CurrentUser, dashboard: DashboardDep, bot_id: UUID | None = None, days: UsageDays = 7
) -> UsageDetail:
    return await dashboard.usage(user=user, bot_id=bot_id, days=days)


@router.get("/turns")
async def turns(
    user: CurrentUser,
    dashboard: DashboardDep,
    bot_id: UUID | None = None,
    before: UUID | None = None,
    days: UsageDays | None = None,
) -> list[TurnListItem]:
    return await dashboard.turns(user=user, bot_id=bot_id, before=before, days=days)


@router.get("/events")
async def events(
    user: CurrentUser, dashboard: DashboardDep, bot_id: UUID | None = None, before: UUID | None = None
) -> list[EventListItem]:
    return await dashboard.events(user=user, bot_id=bot_id, before=before)


@router.get("/notifications")
async def notifications(user: CurrentUser, dashboard: DashboardDep) -> list[NotificationListItem]:
    return await dashboard.notifications(user=user)


async def get_chat(
    db: Database,
    bots: BotRegistryDep,
    access: AccessDep,
    conversation: BotConversationDep,
    events: EventSinkDep,
) -> ChatProtocol:
    return ChatService(db=db, bots=bots, access=access, conversation=conversation, events=events)


ChatDep = Annotated[ChatProtocol, Depends(get_chat)]


@router.get("/threads")
async def threads(
    *,
    user: CurrentUser,
    chat: ChatDep,
    response: Response,
    archived: bool = False,
    before: UUID | None = None,
    search: Annotated[str, StringConstraints(max_length=100)] = "",
) -> list[ThreadListItem]:
    response.headers["Cache-Control"] = "private, no-store"
    return await chat.threads(user=user, archived=archived, before=before, search=search)


@router.get("/bots/{name}/threads/{thread_id}")
async def thread_history(
    *,
    thread_id: UUID,
    user: CurrentUser,
    bot: UsableBot,
    chat: ChatDep,
    response: Response,
    before: UUID | None = None,
) -> ThreadDetail:
    response.headers["Cache-Control"] = "private, no-store"
    return await chat.history(user=user, bot=bot, thread_id=thread_id, before=before)


@router.post("/bots/{name}/threads", status_code=status.HTTP_202_ACCEPTED)
async def send_message(
    message: ChatMessageCreate, user: CurrentUser, bot: UsableBot, chat: ChatDep, db: Database
) -> ThreadListItem:
    thread = await chat.send(user=user, bot=bot, message=message)
    await db.commit()
    return thread


@router.patch("/bots/{name}/threads/{thread_id}")
async def update_thread(
    *, thread_id: UUID, changes: ThreadPatch, user: CurrentUser, bot: UsableBot, chat: ChatDep, db: Database
) -> ThreadListItem:
    thread = await chat.patch(user=user, bot=bot, thread_id=thread_id, changes=changes)
    await db.commit()
    return thread
