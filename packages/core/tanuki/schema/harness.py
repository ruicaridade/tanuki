from pydantic import JsonValue

from tanuki.schema.base import Schema
from tanuki_protocol.turns import HarnessMessage, HarnessResult, MessagePart, MessageRole

__all__ = ["HarnessMessage", "HarnessResult", "HarnessState", "MessagePart", "MessageRole"]


class HarnessState(Schema):
    runtime: str | None = None
    harness: str | None
    payload: JsonValue
