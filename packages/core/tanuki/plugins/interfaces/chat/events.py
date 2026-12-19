from typing import ClassVar, Self
from uuid import UUID

from tanuki.plugins.interfaces.chat.models import ChatThread
from tanuki.plugins.interfaces.chat.schema import ThreadStatus
from tanuki.schema.events.base import PersonalEvent


class ThreadCreated(PersonalEvent):
    type: ClassVar[str] = "dashboard.thread.created"
    thread_id: UUID
    bot_id: UUID


class ThreadUpdated(PersonalEvent):
    type: ClassVar[str] = "dashboard.thread.updated"
    thread_id: UUID
    bot_id: UUID


class ThreadStatusChanged(PersonalEvent):
    type: ClassVar[str] = "dashboard.thread_status.changed"
    trigger_fields: ClassVar[tuple[str, ...]] = ("status", "archived")
    thread_id: UUID
    bot_id: UUID
    status: ThreadStatus
    archived: bool

    @classmethod
    def from_thread(cls, thread: ChatThread) -> Self:
        return cls(
            bot_id=thread.bot_id,
            thread_id=thread.id,
            user_id=thread.user_id,
            status=thread.status,
            archived=thread.archived,
        )
