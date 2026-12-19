from datetime import datetime
from enum import StrEnum
from typing import Annotated
from uuid import UUID

from pydantic import StringConstraints, field_validator

from tanuki.schema.base import Schema

ThreadTitle = Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=100)]


INPUT_MARKER = "[NEEDS_INPUT]"


def needs_input(text: str) -> bool:
    body, _, last = text.rstrip().rpartition("\n")
    return bool(body.strip()) and last.strip() == INPUT_MARKER


class ThreadStatus(StrEnum):
    WORKING = "working"
    NEEDS_INPUT = "needs_input"
    DONE = "done"
    FAILED = "failed"
    IDLE = "idle"


class ThreadListItem(Schema):
    id: UUID
    bot_id: UUID
    title: ThreadTitle
    archived: bool
    status: ThreadStatus
    awaiting_approval: bool = False
    last_message_id: UUID
    updated_at: datetime


class ThreadPatch(Schema):
    title: ThreadTitle | None = None
    archived: bool | None = None
    acknowledge_message_id: UUID | None = None


class ChatMessageCreate(Schema):
    thread_id: UUID | None = None
    text: Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=50000)]


class ChatMessageListItem(Schema):
    id: UUID
    occurred_at: datetime
    text: str
    outcome: str | None
    reply: str | None

    @field_validator("reply")
    @classmethod
    def visible_reply(cls, value: str | None) -> str | None:
        if value is not None and needs_input(text=value):
            return value.rstrip().rpartition("\n")[0].rstrip()
        return value


class ThreadDetail(Schema):
    thread: ThreadListItem
    messages: list[ChatMessageListItem]
