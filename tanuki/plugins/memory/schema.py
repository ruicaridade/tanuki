from datetime import datetime
from enum import StrEnum
from typing import Annotated
from uuid import UUID

from pydantic import Field, StringConstraints

from tanuki.schema.base import Schema
from tanuki.schema.bot import BotSessionId

PLUGIN_NAME = "memory"


class TranscriptRole(StrEnum):
    REQUEST = "request"
    RESPONSE = "response"


class TranscriptSearch(Schema):
    query: Annotated[
        str,
        StringConstraints(strip_whitespace=True, min_length=1, max_length=500),
        Field(description="Words to look for, as in a web search; quote a phrase to match it exactly."),
    ]
    limit: Annotated[int, Field(ge=1, le=25)] = 10


class ReactionDetail(Schema):
    actor_id: str
    emoji: str
    added: bool
    occurred_at: datetime


class TranscriptMatch(Schema):
    conversation_id: str
    position: int
    role: TranscriptRole
    occurred_at: datetime
    excerpt: str
    reactions: list[ReactionDetail]


class TranscriptRead(Schema):
    conversation_id: BotSessionId
    start: Annotated[int, Field(ge=0, description="Position of the first message to read.")] = 0
    count: Annotated[int, Field(ge=1, le=50)] = 20


class TranscriptLine(Schema):
    position: int
    role: TranscriptRole
    occurred_at: datetime
    text: str


class TranscriptMessage(TranscriptLine):
    reactions: list[ReactionDetail]


class TranscriptExcerpt(Schema):
    conversation_id: str
    total: int
    lines: list[TranscriptMessage]


class MemoryListItem(TranscriptLine):
    conversation_id: str
    id: UUID
