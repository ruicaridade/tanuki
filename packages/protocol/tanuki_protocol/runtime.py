from enum import StrEnum
from typing import Annotated, Literal
from uuid import UUID

from pydantic import Field, JsonValue, StringConstraints, model_validator

from tanuki_protocol.isolation import Placement
from tanuki_protocol.turns import HarnessResult, Schema, TurnUsage

type HarnessKind = Literal["pydantic-ai", "claude", "codex"]
CALL_ID_META = "tanuki/callId"
FILE_TOOLS = frozenset({"read", "write", "edit", "shell"})
RuntimeName = Annotated[str, StringConstraints(pattern=r"^[a-z][a-z0-9_-]{0,62}$")]
DEFAULT_RUNTIME_NAMES: dict[HarnessKind, str] = {
    "pydantic-ai": "bedrock",
    "claude": "claude",
    "codex": "codex",
}


class BotThinking(StrEnum):
    FAST = "fast"
    DEEP = "deep"


class Registration(Schema):
    placement: Placement = Placement()
    version: Literal[4]
    worker: UUID
    runtime: RuntimeName
    harness: HarnessKind
    models: frozenset[str] = Field(min_length=1)


class Assignment(Schema):
    skills: dict[str, str] = Field(default_factory=dict, repr=False)
    placement: Placement = Placement()
    version: Literal[4] = 4
    runtime: RuntimeName
    execution: UUID
    lease: str = Field(repr=False)
    model: str
    session: str
    instructions: str
    text: str
    state: JsonValue
    resume: JsonValue = None
    thinking: BotThinking
    builtin_tools: frozenset[str]
    isolated: bool
    workspace: bool = False
    output_schema: dict[str, JsonValue] | None
    timeout: float = Field(gt=0)
    request_limit: int = Field(gt=0)


type RuntimeEventKind = Literal[
    "started",
    "ready",
    "steer",
    "request",
    "usage.updated",
    "checkpoint",
    "heartbeat",
    "failed",
    "interrupted",
    "completed",
]


class RuntimeEvent(Schema):
    sequence: int = Field(ge=1)
    kind: RuntimeEventKind
    usage: TurnUsage | None = None
    checkpoint: JsonValue = None
    result: HarnessResult | None = None

    @model_validator(mode="after")
    def validate_result(self) -> RuntimeEvent:
        if (self.kind == "usage.updated") != (self.usage is not None):
            raise ValueError("Only usage updates must carry usage")
        if (self.kind == "checkpoint") != (self.checkpoint is not None):
            raise ValueError("Only checkpoints must carry harness state")
        if (self.kind == "completed") != (self.result is not None):
            raise ValueError("Only completed events must carry a result")
        return self


class Receipt(Schema):
    sequence: int
    steering: list[str] = Field(default_factory=list)
    instructions: str | None = None


class FileRequest(Schema):
    identifier: UUID
    operation: Literal["read", "write"]
    path: str
    limit: int = Field(gt=0)
    replace: bool = True


class FileOutcome(Schema):
    identifier: UUID
    error: str | None = None
