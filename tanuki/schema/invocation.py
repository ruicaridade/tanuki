from datetime import datetime
from enum import StrEnum
from uuid import UUID

from tanuki.schema.base import Schema
from tanuki.schema.events.base import Event


class InvocationStatus(StrEnum):
    PENDING = "pending"
    RUNNING = "running"
    DONE = "done"
    FAILED = "failed"


class ConcurrencyKey(Schema):
    key: str
    limit: int


class InvocationPlan(Schema):
    handler: str
    keys: list[ConcurrencyKey]
    max_attempts: int


class InvocationClaim(Schema):
    invocation_id: UUID
    handler: str
    attempt: int
    max_attempts: int
    event: Event


class ArchivedEvent(Schema):
    id: UUID
    type: str
    key: str
    occurred_at: datetime
    causation_id: UUID | None
    correlation_id: UUID
    hops: int
    payload: str
    invocations: list[ArchivedInvocation]


class ArchivedInvocation(Schema):
    handler: str
    status: InvocationStatus
    attempts: int
    failure_reason: str | None
