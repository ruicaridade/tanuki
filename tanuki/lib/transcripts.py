from pydantic_ai.messages import (
    BinaryContent,
    ModelMessage,
    ModelRequest,
    ModelResponse,
    TextPart,
    ToolCallPart,
    ToolReturnPart,
    UserPromptPart,
)

from tanuki.schema.transcript import TranscriptRole

MAX_TEXT = 200_000
RECALL_TOOLS = frozenset({"search_memory", "read_conversation"})


def render_message(message: ModelMessage) -> tuple[TranscriptRole, str]:
    match message:
        case ModelRequest():
            lines = [_request_line(part=part) for part in message.parts]
            role = TranscriptRole.REQUEST
        case ModelResponse():
            lines = [_response_line(part=part) for part in message.parts]
            role = TranscriptRole.RESPONSE

    return role, "\n".join(line for line in lines if line)[:MAX_TEXT]


def _request_line(part: object) -> str:
    match part:
        case UserPromptPart(content=str() as content):
            return content
        case UserPromptPart(content=content):
            return "\n".join(item if isinstance(item, str) else "[attachment]" for item in content)
        case ToolReturnPart(content=BinaryContent()) if part.tool_name not in RECALL_TOOLS:
            return f"[{part.tool_name} returned] [image]"
        case ToolReturnPart() if part.tool_name not in RECALL_TOOLS:
            return f"[{part.tool_name} returned] {part.model_response_str()}"
        case _:
            return ""


def _response_line(part: object) -> str:
    match part:
        case TextPart():
            return part.content
        case ToolCallPart() if part.tool_name not in RECALL_TOOLS:
            return f"[called {part.tool_name}] {part.args_as_json_str()}"
        case _:
            return ""
