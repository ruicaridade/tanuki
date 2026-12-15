from datetime import datetime
from typing import Annotated
from uuid import UUID

from pydantic import StringConstraints

from tanuki.schema.base import Schema

ThreadTitle = Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=100)]


class ThreadListItem(Schema):
    id: UUID
    bot_id: UUID
    title: ThreadTitle
    archived: bool
    last_message_id: UUID
    updated_at: datetime


class ThreadPatch(Schema):
    title: ThreadTitle | None = None
    archived: bool | None = None


class ChatMessageCreate(Schema):
    thread_id: UUID | None = None
    text: Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=50000)]


class ChatMessageListItem(Schema):
    id: UUID
    occurred_at: datetime
    text: str
    outcome: str | None
    reply: str | None


class ThreadDetail(Schema):
    thread: ThreadListItem
    messages: list[ChatMessageListItem]
