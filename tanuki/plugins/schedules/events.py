from datetime import datetime
from typing import Annotated, ClassVar, override
from uuid import UUID

from pydantic import Field

from tanuki.lib.memory import private_memory_actor
from tanuki.schema.events.base import Conversational


class ScheduleTriggered(Conversational):
    type: ClassVar[str] = "schedules.trigger.fired"

    subscription_ids: Annotated[frozenset[UUID], Field(min_length=1, max_length=1)]
    cron: str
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
