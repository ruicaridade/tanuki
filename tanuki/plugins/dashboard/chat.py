from typing import override
from uuid import UUID, uuid7

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.clock import utc_now
from tanuki.lib.events import EventSink
from tanuki.models.bot import Bot
from tanuki.models.user import User
from tanuki.plugins.dashboard import queries
from tanuki.plugins.dashboard.errors import ThreadNotFoundError
from tanuki.plugins.dashboard.events import ThreadCreated, ThreadUpdated
from tanuki.plugins.dashboard.models import ChatThread
from tanuki.plugins.dashboard.proto import ChatProtocol
from tanuki.plugins.dashboard.schema import (
    ChatMessageCreate,
    ChatMessageListItem,
    ThreadDetail,
    ThreadListItem,
    ThreadPatch,
)
from tanuki.proto import BotAccessProtocol, BotConversationProtocol, BotRegistryProtocol
from tanuki.schema.bot import BotMessageCreate

PAGE_SIZE = 40


class ChatService(ChatProtocol):
    def __init__(
        self,
        db: AsyncSession,
        bots: BotRegistryProtocol,
        access: BotAccessProtocol,
        conversation: BotConversationProtocol,
        events: EventSink,
    ) -> None:
        self.db = db
        self.bots = bots
        self.access = access
        self.conversation = conversation
        self.events = events

    @override
    async def threads(
        self, user: User, archived: bool, before: UUID | None, search: str
    ) -> list[ThreadListItem]:
        bots = await self.access.accessible(bots=await self.bots.list_bots(), user_id=user.id)
        rows = await queries.list_threads(
            db=self.db,
            user_id=user.id,
            bot_ids=[bot.id for bot in bots],
            archived=archived,
            before=before,
            search=search,
            limit=PAGE_SIZE,
        )
        return [ThreadListItem.model_validate(row, from_attributes=True) for row in rows]

    async def _thread(self, user: User, bot: Bot, thread_id: UUID, *, lock: bool = False) -> ChatThread:
        thread = await queries.find_thread(
            db=self.db, user_id=user.id, bot_id=bot.id, thread_id=thread_id, lock=lock
        )
        if thread is None:
            raise ThreadNotFoundError()
        return thread

    @override
    async def history(self, user: User, bot: Bot, thread_id: UUID, before: UUID | None) -> ThreadDetail:
        thread = await self._thread(user=user, bot=bot, thread_id=thread_id)
        rows = await queries.list_thread_messages(db=self.db, thread=thread, before=before, limit=PAGE_SIZE)
        return ThreadDetail(
            thread=ThreadListItem.model_validate(thread, from_attributes=True),
            messages=[ChatMessageListItem.model_validate(row) for row in rows],
        )

    @override
    async def send(self, user: User, bot: Bot, message: ChatMessageCreate) -> ThreadListItem:
        thread = None
        if message.thread_id is not None:
            thread = await self._thread(user=user, bot=bot, thread_id=message.thread_id, lock=True)

        identifier = message.thread_id or uuid7()
        sent = await self.conversation.send_message(
            bot=bot, user=user, message=BotMessageCreate(session_id=identifier.hex, text=message.text)
        )
        if thread is None:
            thread = await queries.create_thread(
                db=self.db,
                thread_id=identifier,
                bot_id=bot.id,
                user_id=user.id,
                title=" ".join(message.text.split())[:100].rstrip(),
                message_id=sent.message_id,
                at=utc_now(),
            )
            await self.events.emit(event=ThreadCreated(bot_id=bot.id, thread_id=identifier, user_id=user.id))
        else:
            await queries.update_thread(
                db=self.db,
                thread=thread,
                title=thread.title,
                archived=False,
                last_message_id=sent.message_id,
                updated_at=utc_now(),
            )
            await self.events.emit(event=ThreadUpdated(bot_id=bot.id, thread_id=identifier, user_id=user.id))

        return ThreadListItem.model_validate(thread, from_attributes=True)

    @override
    async def patch(self, user: User, bot: Bot, thread_id: UUID, changes: ThreadPatch) -> ThreadListItem:
        thread = await self._thread(user=user, bot=bot, thread_id=thread_id, lock=True)
        title = changes.title if changes.title is not None else thread.title
        archived = changes.archived if changes.archived is not None else thread.archived

        if title != thread.title or archived != thread.archived:
            await queries.update_thread(
                db=self.db,
                thread=thread,
                title=title,
                archived=archived,
                last_message_id=thread.last_message_id,
                updated_at=thread.updated_at,
            )
            await self.events.emit(event=ThreadUpdated(bot_id=bot.id, thread_id=thread.id, user_id=user.id))

        return ThreadListItem.model_validate(thread, from_attributes=True)
