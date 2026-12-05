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


class HarnessToolUseKind(StrEnum):
    TOOL_USE = "tool_use"
    SERVER_TOOL_USE = "server_tool_use"
    MCP_TOOL_USE = "mcp_tool_use"


class HarnessToolStatus(StrEnum):
    SUCCESS = "success"
    ERROR = "error"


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


class HarnessManagedMemory(HarnessSchema):
    arn: str | None = None


class HarnessMemory(HarnessSchema):
    managed_memory_configuration: HarnessManagedMemory | None = None


class HarnessState(HarnessSchema):
    harness_id: str
    arn: str
    harness_version: str | None = None
    status: HarnessStatus
    failure_reason: str | None = None
    memory: HarnessMemory | None = None

    @property
    def memory_arn(self) -> str | None:
        if self.memory is None or self.memory.managed_memory_configuration is None:
            return None

        return self.memory.managed_memory_configuration.arn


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
    kind: HarnessToolUseKind | None = Field(default=None, alias="type")
    server_name: str | None = None


class HarnessToolResultStart(HarnessSchema):
    tool_use_id: str
    status: HarnessToolStatus | None = None


class HarnessBlockStart(HarnessSchema):
    tool_use: HarnessToolUseStart | None = None
    tool_result: HarnessToolResultStart | None = None


class HarnessContentBlockStart(HarnessSchema):
    content_block_index: int
    start: HarnessBlockStart


class HarnessToolUseDelta(HarnessSchema):
    arguments: str = Field(alias="input")


class HarnessToolResultDelta(HarnessSchema):
    text: str | None = None
    data: JsonValue = Field(default=None, alias="json")


class HarnessReasoningDelta(HarnessSchema):
    text: str | None = None
    signature: str | None = None


class HarnessBlockDelta(HarnessSchema):
    text: str | None = None
    tool_use: HarnessToolUseDelta | None = None
    tool_result: list[HarnessToolResultDelta] | None = None
    reasoning_content: HarnessReasoningDelta | None = None


class HarnessContentBlockDelta(HarnessSchema):
    content_block_index: int
    delta: HarnessBlockDelta


class HarnessContentBlockStop(HarnessSchema):
    content_block_index: int


class HarnessMessageStop(HarnessSchema):
    stop_reason: HarnessStopReason


class HarnessTokenUsage(HarnessSchema):
    input_tokens: int
    output_tokens: int
    total_tokens: int
    cache_read_input_tokens: int | None = None
    cache_write_input_tokens: int | None = None


class HarnessMetrics(HarnessSchema):
    latency_ms: int


class HarnessMetadata(HarnessSchema):
    usage: HarnessTokenUsage
    metrics: HarnessMetrics


class HarnessStreamEvent(HarnessSchema):
    message_start: HarnessMessageStart | None = None
    content_block_start: HarnessContentBlockStart | None = None
    content_block_delta: HarnessContentBlockDelta | None = None
    content_block_stop: HarnessContentBlockStop | None = None
    message_stop: HarnessMessageStop | None = None
    metadata: HarnessMetadata | None = None
