from typing import ClassVar
from uuid import UUID

from tanuki.schema.events.base import PersonalEvent


class ThreadCreated(PersonalEvent):
    type: ClassVar[str] = "dashboard.thread.created"
    thread_id: UUID
    bot_id: UUID


class ThreadUpdated(PersonalEvent):
    type: ClassVar[str] = "dashboard.thread.updated"
    thread_id: UUID
    bot_id: UUID
