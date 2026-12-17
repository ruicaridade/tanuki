from uuid import UUID

from fastapi import APIRouter, Depends, Request, Response, status

from tanuki.errors.bot import BuiltinBotError
from tanuki.errors.control import ApprovalUnavailableError
from tanuki.errors.skill import SkillFileBinaryError, SkillTooLargeError
from tanuki.lib.clock import utc_now
from tanuki.lib.dependencies import (
    AccessDep,
    AdminUser,
    BotConversationDep,
    BotRegistryDep,
    ConnectionDep,
    CurrentBot,
    CurrentUser,
    Database,
    EditableBot,
    OwnedBot,
    SkillDep,
    UsableBot,
)
from tanuki.lib.dependencies import get_current_user as authenticate
from tanuki.lib.plugin import read_body
from tanuki.lib.skills import ARCHIVE_LIMIT, SKILL_FILE, SKILL_FILE_LIMIT
from tanuki.lib.state import EventSinkDep
from tanuki.queries import control
from tanuki.schema.access import BotGrantCreate, BotGrantListItem
from tanuki.schema.bot import (
    BotCreate,
    BotDetail,
    BotListItem,
    BotMessageCreate,
    BotMessageDetail,
    BotPatch,
)
from tanuki.schema.connection import BotConnectionDetail, BotConnectionUpdate, PluginHandle
from tanuki.schema.control import ApprovalDetail, ApprovalUpdate, ControlUpdate
from tanuki.schema.error import ErrorDetail
from tanuki.schema.events.control import ApprovalDecided, ControlUpdated
from tanuki.schema.identity import UserEmail
from tanuki.schema.skill import (
    BotSkillDetail,
    BotSkillListItem,
    SkillFileDetail,
    SkillFileUpdate,
    SkillGroup,
    SkillName,
    SkillPath,
)

router = APIRouter(
    prefix="/bots",
    tags=["bots"],
    dependencies=[Depends(authenticate)],
    responses={status.HTTP_401_UNAUTHORIZED: {"model": ErrorDetail}},
)


@router.get("")
async def list_bots(
    user: CurrentUser, registry: BotRegistryDep, access: AccessDep, db: Database
) -> list[BotListItem]:
    found = await registry.list_bots()
    allowed = await access.accessible(bots=found, user_id=user.id)
    await db.commit()
    return [BotListItem.model_validate(bot) for bot in allowed]


@router.post(
    "",
    status_code=status.HTTP_201_CREATED,
    responses={status.HTTP_409_CONFLICT: {"model": ErrorDetail}},
)
async def create_bot(
    draft: BotCreate, user: CurrentUser, registry: BotRegistryDep, access: AccessDep, db: Database
) -> BotDetail:
    bot = await registry.create_bot(draft=draft)
    await access.grant_owner(bot=bot, user_id=user.id)
    await db.commit()
    return BotDetail.model_validate(bot)


@router.get(
    "/{name}",
    responses={
        status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
        status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
    },
)
async def read_bot(bot: UsableBot, db: Database) -> BotDetail:
    await db.commit()
    return BotDetail.model_validate(bot)


@router.patch(
    "/{name}",
    responses={
        status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
        status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
        status.HTTP_409_CONFLICT: {"model": ErrorDetail},
    },
)
async def update_bot(
    bot: EditableBot, changes: BotPatch, registry: BotRegistryDep, db: Database
) -> BotDetail:
    updated = await registry.update_bot(bot=bot, changes=changes)
    await db.commit()
    return BotDetail.model_validate(updated)


@router.delete(
    "/{name}",
    status_code=status.HTTP_204_NO_CONTENT,
    responses={
        status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
        status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
    },
)
async def delete_bot(bot: OwnedBot, registry: BotRegistryDep, db: Database) -> Response:
    await registry.delete_bot(bot=bot)
    await db.commit()
    return Response(status_code=status.HTTP_204_NO_CONTENT)


@router.get(
    "/{name}/grants",
    responses={
        status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
        status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
    },
)
async def list_grants(bot: UsableBot, access: AccessDep, db: Database) -> list[BotGrantListItem]:
    found = await access.list_grants(bot=bot)
    await db.commit()
    return found


@router.put(
    "/{name}/grants",
    responses={
        status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
        status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
        status.HTTP_409_CONFLICT: {"model": ErrorDetail},
    },
)
async def put_grant(
    bot: OwnedBot, grant: BotGrantCreate, user: CurrentUser, access: AccessDep, db: Database
) -> list[BotGrantListItem]:
    await access.grant(bot=bot, email=grant.email, level=grant.level, granted_by=user.id)
    found = await access.list_grants(bot=bot)
    await db.commit()
    return found


@router.delete(
    "/{name}/grants/{email}",
    status_code=status.HTTP_204_NO_CONTENT,
    responses={
        status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
        status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
        status.HTTP_409_CONFLICT: {"model": ErrorDetail},
    },
)
async def delete_grant(
    bot: OwnedBot, email: UserEmail, user: CurrentUser, access: AccessDep, db: Database
) -> Response:
    await access.revoke(bot=bot, email=email, revoked_by=user.id)
    await db.commit()
    return Response(status_code=status.HTTP_204_NO_CONTENT)


connection_router = APIRouter()


@connection_router.get(
    "/{name}/connections",
    responses={
        status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
        status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
    },
)
async def list_bot_connections(
    bot: UsableBot, connections: ConnectionDep, db: Database
) -> list[BotConnectionDetail]:
    found = await connections.list_bot_connections(bot=bot)
    await db.commit()
    return found


@connection_router.put(
    "/{name}/connections/{plugin}",
    responses={
        status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
        status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
        status.HTTP_422_UNPROCESSABLE_CONTENT: {"model": ErrorDetail},
    },
)
async def put_bot_connection(
    *,
    bot: CurrentBot,
    plugin: PluginHandle,
    request: BotConnectionUpdate,
    user: AdminUser,
    connections: ConnectionDep,
    db: Database,
) -> BotConnectionDetail:
    assigned = await connections.assign(bot=bot, plugin=plugin, request=request, assigned_by=user.id)
    await db.commit()
    return assigned


@connection_router.delete(
    "/{name}/connections/{plugin}",
    status_code=status.HTTP_204_NO_CONTENT,
    responses={
        status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
        status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
    },
)
async def delete_bot_connection(
    bot: CurrentBot, plugin: PluginHandle, user: AdminUser, connections: ConnectionDep, db: Database
) -> Response:
    await connections.unassign(bot=bot, plugin=plugin, unassigned_by=user.id)
    await db.commit()
    return Response(status_code=status.HTTP_204_NO_CONTENT)


router.include_router(connection_router)


@router.get("/{name}/inherited-skills")
async def inherited_skills(bot: UsableBot, skills: SkillDep, db: Database) -> list[SkillGroup]:
    groups = await skills.inherited(bot=bot)
    await db.commit()
    return groups


@router.get(
    "/{name}/skills",
    responses={
        status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
        status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
    },
)
async def list_skills(bot: UsableBot, skills: SkillDep, db: Database) -> list[BotSkillListItem]:
    found = await skills.list_skills(bot=bot)
    await db.commit()
    return [BotSkillListItem.model_validate(skill) for skill in found]


@router.get(
    "/{name}/skills/{skill}",
    responses={
        status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
        status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
    },
)
async def get_skill(bot: UsableBot, skill: SkillName, skills: SkillDep, db: Database) -> BotSkillDetail:
    found = await skills.get_skill(bot=bot, name=skill)
    await db.commit()
    return BotSkillDetail.model_validate(found)


@router.put(
    "/{name}/skills/{skill}",
    max_body_size=ARCHIVE_LIMIT,
    openapi_extra={
        "requestBody": {
            "required": True,
            "content": {
                "application/zip": {"schema": {"type": "string", "format": "binary"}},
                "text/markdown": {"schema": {"type": "string"}},
            },
        }
    },
    responses={
        status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
        status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
        status.HTTP_409_CONFLICT: {"model": ErrorDetail},
        status.HTTP_413_CONTENT_TOO_LARGE: {"model": ErrorDetail},
        status.HTTP_422_UNPROCESSABLE_CONTENT: {"model": ErrorDetail},
    },
)
async def put_skill(
    *,
    bot: EditableBot,
    skill: SkillName,
    request: Request,
    user: CurrentUser,
    skills: SkillDep,
    db: Database,
) -> BotSkillDetail:
    media_type = request.headers.get("content-type", "").partition(";")[0].strip().lower()

    if media_type == "text/markdown":
        manifest = await read_body(request=request, limit=SKILL_FILE_LIMIT)
        saved = await skills.write_file(
            bot=bot, name=skill, path=SKILL_FILE, content=manifest, user_id=user.id
        )
    else:
        archive = await read_body(request=request, limit=ARCHIVE_LIMIT)
        saved = await skills.replace_skill(bot=bot, name=skill, archive=archive, user_id=user.id)

    await db.commit()
    return BotSkillDetail.model_validate(saved)


@router.delete(
    "/{name}/skills/{skill}",
    status_code=status.HTTP_204_NO_CONTENT,
    responses={
        status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
        status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
    },
)
async def delete_skill(
    bot: EditableBot, skill: SkillName, user: CurrentUser, skills: SkillDep, db: Database
) -> Response:
    await skills.delete_skill(bot=bot, name=skill, user_id=user.id)
    await db.commit()
    return Response(status_code=status.HTTP_204_NO_CONTENT)


@router.post(
    "/{name}/messages",
    status_code=status.HTTP_202_ACCEPTED,
    responses={
        status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
        status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
    },
)
async def send_message(
    bot: UsableBot,
    message: BotMessageCreate,
    user: CurrentUser,
    conversation: BotConversationDep,
    db: Database,
) -> BotMessageDetail:
    accepted = await conversation.send_message(bot=bot, message=message, user=user)
    await db.commit()
    return accepted


@router.get(
    "/{name}/messages/{message_id}",
    responses={
        status.HTTP_403_FORBIDDEN: {"model": ErrorDetail},
        status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
    },
)
async def read_message(
    bot: UsableBot,
    message_id: UUID,
    user: CurrentUser,
    conversation: BotConversationDep,
    db: Database,
) -> BotMessageDetail:
    found = await conversation.read_message(bot=bot, message_id=message_id, user=user)
    await db.commit()
    return found


skill_files = APIRouter()


@skill_files.get("/{name}/skills/{skill}/file")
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


@skill_files.put("/{name}/skills/{skill}/file", max_body_size=ARCHIVE_LIMIT)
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


router.include_router(skill_files)


@router.get("/{name}/controls")
async def controls(bot: OwnedBot, db: Database) -> ControlUpdate:
    policy = await control.find_control(db=db, bot_id=bot.id)
    return ControlUpdate.model_validate(policy, from_attributes=True) if policy else ControlUpdate()


@router.put("/{name}/controls")
async def change_controls(
    bot: OwnedBot, user: CurrentUser, policy: ControlUpdate, db: Database, events: EventSinkDep
) -> ControlUpdate:
    await control.update_control(db=db, bot_id=bot.id, policy=policy)
    await events.emit(event=ControlUpdated(bot_id=bot.id, user_id=user.id, policy=policy))
    if policy.paused:
        for pending in await control.list_pending_approvals(db=db, bot_id=bot.id, now=utc_now()):
            await _decide(
                db=db, events=events, bot_id=bot.id, user_id=user.id, approval_id=pending.id, approved=False
            )
    await db.commit()
    return policy


@router.get("/{name}/approvals")
async def approvals(bot: OwnedBot, db: Database) -> list[ApprovalDetail]:
    pending = await control.list_pending_approvals(db=db, bot_id=bot.id, now=utc_now())
    return [ApprovalDetail.model_validate(item, from_attributes=True) for item in pending]


async def _decide(
    *, db: Database, events: EventSinkDep, bot_id: UUID, user_id: UUID, approval_id: UUID, approved: bool
) -> ApprovalDetail:
    item = await control.find_pending_approval(db=db, bot_id=bot_id, approval_id=approval_id, now=utc_now())
    if not item:
        raise ApprovalUnavailableError()
    await control.update_approval(db=db, item=item, user_id=user_id, approved=approved)
    await events.emit(
        event=ApprovalDecided(
            bot_id=bot_id,
            user_id=user_id,
            approval_id=item.id,
            approved=approved,
            workflow_id=item.workflow_id,
        )
    )
    return ApprovalDetail.model_validate(item, from_attributes=True)


@router.put("/{name}/approvals/{approval_id}")
async def decide_approval(
    *,
    bot: OwnedBot,
    user: CurrentUser,
    approval_id: UUID,
    decision: ApprovalUpdate,
    db: Database,
    events: EventSinkDep,
) -> ApprovalDetail:
    result = await _decide(
        db=db,
        events=events,
        bot_id=bot.id,
        user_id=user.id,
        approval_id=approval_id,
        approved=decision.approved,
    )
    await db.commit()
    return result
