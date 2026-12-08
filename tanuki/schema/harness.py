from enum import StrEnum
from typing import Annotated

from pydantic import ConfigDict, Field, JsonValue, StringConstraints
from pydantic.alias_generators import to_camel

from tanuki.schema.base import Schema

HarnessSessionId = Annotated[
    str,
    StringConstraints(min_length=33, max_length=100, pattern=r"^[a-zA-Z0-9][a-zA-Z0-9_-]*$"),
]


HarnessActorId = Annotated[
    str, StringConstraints(min_length=1, max_length=100, pattern=r"^[a-zA-Z0-9][a-zA-Z0-9_-]*$")
]


class HarnessSchema(Schema):
    model_config = ConfigDict(
        extra="ignore",
        alias_generator=to_camel,
        validate_by_name=True,
        validate_by_alias=True,
    )


class HarnessStatus(StrEnum):
    CREATING = "CREATING"
    CREATE_FAILED = "CREATE_FAILED"
    UPDATING = "UPDATING"
    UPDATE_FAILED = "UPDATE_FAILED"
    READY = "READY"
    DELETING = "DELETING"
    DELETE_FAILED = "DELETE_FAILED"


class HarnessRole(StrEnum):
    USER = "user"
    ASSISTANT = "assistant"


class HarnessStopReason(StrEnum):
    END_TURN = "end_turn"
    TOOL_USE = "tool_use"
    TOOL_RESULT = "tool_result"
    MAX_TOKENS = "max_tokens"
    STOP_SEQUENCE = "stop_sequence"
    CONTENT_FILTERED = "content_filtered"
    MALFORMED_MODEL_OUTPUT = "malformed_model_output"
    MALFORMED_TOOL_USE = "malformed_tool_use"
    INTERRUPTED = "interrupted"
    PARTIAL_TURN = "partial_turn"
    MODEL_CONTEXT_WINDOW_EXCEEDED = "model_context_window_exceeded"
    MAX_ITERATIONS_EXCEEDED = "max_iterations_exceeded"
    MAX_OUTPUT_TOKENS_EXCEEDED = "max_output_tokens_exceeded"
    TIMEOUT_EXCEEDED = "timeout_exceeded"
    HOOK_STOPPED = "hook_stopped"


class HarnessFunction(Schema):
    name: str
    description: str
    input_schema: dict[str, JsonValue]


class HarnessMemoryStatus(StrEnum):
    CREATING = "CREATING"
    ACTIVE = "ACTIVE"
    UPDATING = "UPDATING"
    FAILED = "FAILED"
    DELETING = "DELETING"


class HarnessMemoryState(HarnessSchema):
    memory_id: str = Field(alias="id")
    arn: str
    status: HarnessMemoryStatus
    failure_reason: str | None = None


class HarnessState(HarnessSchema):
    harness_id: str
    arn: str
    status: HarnessStatus
    failure_reason: str | None = None


class HarnessNoInput(Schema):
    pass


class HarnessToolCall(Schema):
    tool_use_id: str
    name: str
    arguments: str


class HarnessToolResult(Schema):
    tool_use_id: str
    text: str
    failed: bool = False


class HarnessTurn(Schema):
    text: str
    stop_reason: HarnessStopReason | None
    tool_calls: list[HarnessToolCall]


class HarnessMessageStart(HarnessSchema):
    role: HarnessRole


class HarnessToolUseStart(HarnessSchema):
    tool_use_id: str
    name: str


class HarnessToolResultStart(HarnessSchema):
    tool_use_id: str


class HarnessBlockStart(HarnessSchema):
    tool_use: HarnessToolUseStart | None = None
    tool_result: HarnessToolResultStart | None = None


class HarnessContentBlockStart(HarnessSchema):
    content_block_index: int
    start: HarnessBlockStart


class HarnessToolUseDelta(HarnessSchema):
    arguments: Annotated[str, Field(alias="input")]


class HarnessBlockDelta(HarnessSchema):
    text: str | None = None
    tool_use: HarnessToolUseDelta | None = None


class HarnessContentBlockDelta(HarnessSchema):
    content_block_index: int
    delta: HarnessBlockDelta


class HarnessMessageStop(HarnessSchema):
    stop_reason: HarnessStopReason


class HarnessStreamEvent(HarnessSchema):
    message_start: HarnessMessageStart | None = None
    content_block_start: HarnessContentBlockStart | None = None
    content_block_delta: HarnessContentBlockDelta | None = None
    message_stop: HarnessMessageStop | None = None
