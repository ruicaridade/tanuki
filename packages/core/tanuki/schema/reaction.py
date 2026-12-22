from datetime import datetime
from uuid import UUID

from tanuki.schema.base import Schema


class Reaction(Schema):
    hook: str
    queue: str
    partition: str | None
    priority: int | None = None


class ArchivedEvent(Schema):
    id: UUID
    type: str
    key: str
    occurred_at: datetime
    causation_id: UUID | None
    correlation_id: UUID
    hops: int
    payload: str
