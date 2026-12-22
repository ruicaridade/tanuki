from pydantic_ai.messages import (
    BinaryContent,
    ModelMessage,
    ModelMessagesTypeAdapter,
    ModelRequest,
    ModelRequestPart,
    ModelResponsePart,
    TextPart,
    ToolCallPart,
    ToolReturnPart,
    UserPromptPart,
)

from tanuki_protocol.turns import HarnessMessage, MessagePart, MessageRole


def transcript(messages: list[ModelMessage]) -> list[HarnessMessage]:
    payloads = ModelMessagesTypeAdapter.dump_python(messages, mode="json")
    return [
        HarnessMessage(
            role=MessageRole.REQUEST if isinstance(message, ModelRequest) else MessageRole.RESPONSE,
            parts=[line for part in message.parts if (line := _line(part=part)) is not None],
            raw=raw,
        )
        for message, raw in zip(messages, payloads, strict=True)
    ]


def _line(part: ModelRequestPart | ModelResponsePart) -> MessagePart | None:
    match part:
        case UserPromptPart(content=str() as content):
            return MessagePart(text=content)
        case UserPromptPart(content=content):
            return MessagePart(
                text="\n".join(item if isinstance(item, str) else "[attachment]" for item in content)
            )
        case ToolReturnPart():
            value = "[image]" if isinstance(part.content, BinaryContent) else part.model_response_str()
            return MessagePart(tool=part.tool_name, text=f"[{part.tool_name} returned] {value}")
        case TextPart():
            return MessagePart(text=part.content)
        case ToolCallPart():
            return MessagePart(
                tool=part.tool_name, text=f"[called {part.tool_name}] {part.args_as_json_str()}"
            )
        case _:
            return None
