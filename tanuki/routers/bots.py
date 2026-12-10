from uuid import UUID

from fastapi import APIRouter, Depends, Response, status

from tanuki.lib.database import Database
from tanuki.lib.dependencies import (
    AccessDep,
    AdminUser,
    BotConversationDep,
    BotRegistryDep,
    ConnectionDep,
    CurrentBot,
    CurrentUser,
    EditableBot,
    OwnedBot,
    UsableBot,
)
from tanuki.lib.dependencies import get_current_user as authenticate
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
from tanuki.schema.error import ErrorDetail
from tanuki.schema.identity import UserEmail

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


@router.get(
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


@router.put(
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


@router.delete(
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
