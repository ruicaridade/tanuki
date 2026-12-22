from typing import ClassVar
from uuid import UUID

from tanuki.plugins.automation.outcomes.schema import ObservationCreate, OutcomeCreate
from tanuki.schema.events.base import BotEvent


class ExpectationCreated(BotEvent):
    type: ClassVar[str] = "outcomes.expectation.created"
    memory_actor_id: str
    request_id: UUID
    draft: OutcomeCreate


class ObservationRecorded(BotEvent):
    type: ClassVar[str] = "outcomes.observation.recorded"
    source: str
    source_id: UUID
    draft: ObservationCreate
