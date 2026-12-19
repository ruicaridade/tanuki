from typing import ClassVar
from uuid import UUID

from tanuki.plugins.automation.outcomes.schema import ObservationCreate, OutcomeCreate
from tanuki.schema.events.base import Event


class ExpectationCreated(Event):
    type: ClassVar[str] = "outcomes.expectation.created"
    bot_id: UUID
    memory_actor_id: str
    request_id: UUID
    draft: OutcomeCreate


class ObservationRecorded(Event):
    type: ClassVar[str] = "outcomes.observation.recorded"
    bot_id: UUID
    source: str
    source_id: UUID
    draft: ObservationCreate
