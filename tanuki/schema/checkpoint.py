from uuid import UUID

from pydantic import JsonValue
from pydantic_ai.messages import BinaryContent, RetryFeedbackPart, ToolReturn, ToolReturnPart

from tanuki.schema.base import Schema


class SteeringDecision(Schema):
    texts: list[str]
    participants: list[UUID | None]


class ToolOutcome(Schema):
    value: BinaryContent | ToolReturn[JsonValue] | JsonValue = None
    failed_part: ToolReturnPart | None = None
    feedback: RetryFeedbackPart | ToolReturnPart | None = None
    retry: str | None = None
    failure: str | None = None
