from uuid import UUID

from tanuki.schema.base import Schema


class SteeringDecision(Schema):
    texts: list[str]
    participants: list[UUID | None]
