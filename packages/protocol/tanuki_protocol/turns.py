from decimal import Decimal
from enum import StrEnum

from pydantic import BaseModel, ConfigDict, Field, JsonValue


class Schema(BaseModel):
    model_config = ConfigDict(frozen=True, extra="forbid")


class TurnUsage(Schema):
    requests: int = Field(ge=0)
    input_tokens: int = Field(ge=0)
    cache_read_tokens: int = Field(ge=0)
    cache_write_tokens: int = Field(ge=0)
    output_tokens: int = Field(ge=0)
    cost_usd: Decimal | None = Field(ge=0, allow_inf_nan=False)
    tool_calls: int = Field(default=0, ge=0)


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
