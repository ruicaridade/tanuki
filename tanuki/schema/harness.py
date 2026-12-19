from enum import StrEnum

from pydantic import Field, JsonValue

from tanuki.schema.base import Schema
from tanuki.schema.turn import TurnUsage


class MessageRole(StrEnum):
    REQUEST = "request"
    RESPONSE = "response"


class MessagePart(Schema):
    text: str
    tool: str | None = None


class HarnessMessage(Schema):
    role: MessageRole
    parts: list[MessagePart]
    raw: JsonValue


class HarnessState(Schema):
    harness: str
    payload: JsonValue


type SessionContext = HarnessState | list[JsonValue]


class HarnessResult(Schema):
    output: str
    usage: TurnUsage
    messages: list[HarnessMessage] = Field(default_factory=list)
    state: JsonValue = None
