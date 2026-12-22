from datetime import datetime
from typing import ClassVar, override
from uuid import UUID

from tanuki.lib.memory import private_memory_actor
from tanuki.schema.events.base import BotEvent, Event
from tanuki.schema.subscription import SubscriptionCreate
from tanuki.schema.workflow import TimedTrigger


class TimerReviewRequested(BotEvent):
    type: ClassVar[str] = "schedules.verification.requested"
    draft_id: UUID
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


class ScheduleTriggered(TimedTrigger):
    type: ClassVar[str] = "schedules.trigger.fired"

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
