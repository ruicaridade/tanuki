from typing import Literal
from uuid import UUID

from pydantic import Field, JsonValue

from tanuki_protocol.isolation import Placement
from tanuki_protocol.turns import HarnessResult, Schema


class Registration(Schema):
    placement: Placement = Placement()
    version: Literal[1]
    worker: UUID
    harness: str
    models: frozenset[str]


class Assignment(Schema):
    skills: dict[str, str] = Field(default_factory=dict, repr=False)
    placement: Placement = Placement()
    version: Literal[1] = 1
    execution: UUID
    lease: str = Field(repr=False)
    model: str
    session: str
    instructions: str
    text: str
    state: JsonValue
    thinking: str
    builtin_tools: frozenset[str]
    isolated: bool
    output_schema: dict[str, JsonValue] | None
    timeout: float = Field(gt=0)
    request_limit: int = Field(gt=0)


class RuntimeEvent(Schema):
    sequence: int = Field(ge=1)
    kind: Literal["started", "steer", "heartbeat", "failed", "cancelled", "completed"]
    result: HarnessResult | None = None


class Receipt(Schema):
    sequence: int
    steering: list[str] = Field(default_factory=list)
