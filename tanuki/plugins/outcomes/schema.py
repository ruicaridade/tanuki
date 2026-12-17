from datetime import datetime
from typing import Annotated, Literal
from uuid import UUID

from pydantic import AwareDatetime, Field, StringConstraints

from tanuki.schema.base import Schema

Subject = Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=300)]
Statement = Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=2000)]


class OutcomeCreate(Schema):
    subject: Subject
    expectation: Statement
    evaluate_after: AwareDatetime | None = None


class ObservationCreate(Schema):
    outcome_id: UUID
    result: Literal["succeeded", "failed", "unknown", "pending"]
    observation: Statement
    evidence: Annotated[list[Statement], Field(max_length=10, default_factory=list)]


class ObservationDetail(ObservationCreate):
    id: UUID
    source: Literal["model", "human", "integration"]
    source_id: UUID
    created_at: datetime


class OutcomeDetail(OutcomeCreate):
    id: UUID
    request_id: UUID
    created_at: datetime
    observations: list[ObservationDetail] = Field(default_factory=list)


class OutcomeSearch(Schema):
    subject: Subject | None = None
    outcome_id: UUID | None = None
    limit: Annotated[int, Field(ge=1, le=30)] = 10
