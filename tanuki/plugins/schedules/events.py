from datetime import datetime
from typing import Annotated, ClassVar, override
from uuid import UUID

from pydantic import Field

from tanuki.lib.memory import private_memory_actor
from tanuki.schema.events.base import Conversational, Event
from tanuki.schema.subscription import SubscriptionCreate


class TimerReviewRequested(Event):
    type: ClassVar[str] = "schedules.verification.requested"
    draft_id: UUID
    bot_id: UUID
    user_id: UUID
    subscription: SubscriptionCreate


class WakeRequested(Event):
    type: ClassVar[str] = "schedules.wake.requested"
    subscription_id: UUID
    at: datetime


class ScheduleCheckRequested(Event):
    type: ClassVar[str] = "schedules.check.requested"
    subscription_id: UUID
    at: datetime


def trigger_key(subscription_id: UUID, at: datetime) -> str:
    return f"{ScheduleTriggered.type}:{subscription_id}:{at.isoformat()}"


class ScheduleTriggered(Conversational):
    background: ClassVar[bool] = True
    type: ClassVar[str] = "schedules.trigger.fired"

    subscription_ids: Annotated[frozenset[UUID], Field(min_length=1, max_length=1)]
    cron: str | None
    run_at: str | None = None
    direct: bool = False

    @property
    @override
    def workflow_only(self) -> bool:
        return self.direct

    timezone: str
    at: datetime
    manual: bool

    @property
    def subscription_id(self) -> UUID:
        return next(iter(self.subscription_ids))

    @property
    @override
    def conversation_key(self) -> str:
        return f"schedules:{self.subscription_id}"

    @property
    @override
    def actor_id(self) -> str:
        return self.conversation_key

    @property
    @override
    def memory_actor_id(self) -> str:
        return private_memory_actor(self.conversation_key)

    @property
    @override
    def author_bot_id(self) -> UUID | None:
        return None
