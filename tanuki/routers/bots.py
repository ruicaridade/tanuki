from fastapi import APIRouter, Depends, Response, status

from tanuki.lib.database import Database
from tanuki.lib.dependencies import BotConversationDep, BotRegistryDep, CurrentBot, CurrentUser
from tanuki.lib.dependencies import get_current_user as authenticate
from tanuki.schema.bot import (
    BotCreate,
    BotDetail,
    BotListItem,
    BotMessageCreate,
    BotMessageDetail,
    BotPatch,
)
from tanuki.schema.error import ErrorDetail

router = APIRouter(
    prefix="/bots",
    tags=["bots"],
    dependencies=[Depends(authenticate)],
    responses={status.HTTP_401_UNAUTHORIZED: {"model": ErrorDetail}},
)


@router.get("")
async def list_bots(registry: BotRegistryDep, db: Database) -> list[BotListItem]:
    found = await registry.list_bots()
    await db.commit()
    return [BotListItem.model_validate(bot) for bot in found]


@router.post(
    "",
    status_code=status.HTTP_201_CREATED,
    responses={status.HTTP_409_CONFLICT: {"model": ErrorDetail}},
)
async def create_bot(draft: BotCreate, registry: BotRegistryDep, db: Database) -> BotDetail:
    bot = await registry.create_bot(draft=draft)
    await db.commit()
    return BotDetail.model_validate(bot)


@router.get("/{name}", responses={status.HTTP_404_NOT_FOUND: {"model": ErrorDetail}})
async def read_bot(bot: CurrentBot, db: Database) -> BotDetail:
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
async def update_bot(bot: CurrentBot, changes: BotPatch, registry: BotRegistryDep, db: Database) -> BotDetail:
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
async def delete_bot(bot: CurrentBot, registry: BotRegistryDep, db: Database) -> Response:
    await registry.delete_bot(bot=bot)
    await db.commit()
    return Response(status_code=status.HTTP_204_NO_CONTENT)


@router.post(
    "/{name}/messages",
    responses={
        status.HTTP_404_NOT_FOUND: {"model": ErrorDetail},
        status.HTTP_409_CONFLICT: {"model": ErrorDetail},
        status.HTTP_502_BAD_GATEWAY: {"model": ErrorDetail},
    },
)
async def send_message(
    bot: CurrentBot,
    message: BotMessageCreate,
    user: CurrentUser,
    conversation: BotConversationDep,
    db: Database,
) -> BotMessageDetail:
    reply = await conversation.send_message(bot=bot, message=message, user=user)
    await db.commit()
    return reply
