from datetime import datetime
from enum import StrEnum
from typing import Annotated
from uuid import UUID

from pydantic import ConfigDict, Field, StringConstraints

from tanuki.schema.base import Schema

InstructionSummary = Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=500)]


class InstructionUrgency(StrEnum):
    LOW = "low"
    NORMAL = "normal"
    HIGH = "high"


class InstructionCreate(Schema):
    summary: InstructionSummary = Field(
        description="The instruction as one short imperative sentence, such as 'Don't use emojis.'",
    )
    urgency: InstructionUrgency = Field(
        description=(
            "How strongly it was said. high: emphatic, frustrated, shouted, repeated or about safety. "
            "normal: a plain request. low: a suggestion or passing preference."
        ),
    )


class InstructionListItem(Schema):
    model_config = ConfigDict(from_attributes=True)

    id: UUID
    summary: str
    urgency: InstructionUrgency
    session_id: str
    created_at: datetime
    revoked_at: datetime | None


class ScoredInstruction(Schema):
    summary: str
    urgency: InstructionUrgency
    created_at: datetime
    score: float


class DreamDetail(Schema):
    instructions: str = Field(
        description=(
            "The bot's complete standing instructions in markdown, under the headings "
            "'### Urgent', '### Standard' and '### Mild'. Omit empty headings."
        ),
    )
    resolutions: list[str] = Field(
        default_factory=list,
        description="One line per contradiction you resolved, naming what you kept and what you dropped.",
    )
