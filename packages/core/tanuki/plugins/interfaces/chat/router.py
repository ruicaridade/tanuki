from typing import Annotated
from uuid import UUID

from fastapi import APIRouter, Depends, Response, status
from pydantic import StringConstraints

from tanuki.lib.dependencies import (
    AccessDep,
    BotConversationDep,
    BotRegistryDep,
    CurrentUser,
    UsableBot,
)
from tanuki.lib.state import Database, EventSinkDep
from tanuki.plugins.interfaces.chat.proto import ChatProtocol
from tanuki.plugins.interfaces.chat.schema import (
    ChatMessageCreate,
    ThreadDetail,
    ThreadListItem,
    ThreadPatch,
)
from tanuki.plugins.interfaces.chat.service import ChatService

router = APIRouter(tags=["chat"])


async def get_chat(
    db: Database,
    bots: BotRegistryDep,
    access: AccessDep,
    conversation: BotConversationDep,
    events: EventSinkDep,
) -> ChatProtocol:
    return ChatService(db=db, bots=bots, access=access, conversation=conversation, events=events)


ChatDep = Annotated[ChatProtocol, Depends(get_chat)]


@router.get("/threads/settled-count")
async def settled_count(user: CurrentUser, chat: ChatDep, response: Response) -> int:
    response.headers["Cache-Control"] = "private, no-store"
    return await chat.settled_count(user=user)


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
