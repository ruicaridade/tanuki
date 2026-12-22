from abc import abstractmethod
from datetime import datetime
from typing import ClassVar, override
from uuid import UUID, uuid7

from pydantic import ConfigDict, Field

from tanuki.lib.clock import utc_now
from tanuki.schema.base import Schema


class Event(Schema):
    model_config = ConfigDict(frozen=True, extra="forbid")

    type: ClassVar[str]
    trigger_fields: ClassVar[tuple[str, ...]] = ()
    activity: ClassVar[bool] = False
    store_unmatched: ClassVar[bool] = True
    counts_as_hop: ClassVar[bool] = True
    starts_workflows: ClassVar[bool] = True

    id: UUID = Field(default_factory=uuid7)
    key: str | None = None
    occurred_at: datetime = Field(default_factory=utc_now)
    causation_id: UUID | None = None
    correlation_id: UUID | None = None
    trace_parent: str | None = None
    hops: int = 0

    @property
    def dedupe_key(self) -> str:
        return self.key or f"{self.type}:{self.id}"

    @property
    def chain_id(self) -> UUID:
        return self.correlation_id or self.id

    @property
    def acting_bot_id(self) -> UUID | None:
        return None


class BotEvent(Event):
    bot_id: UUID

    @property
    @override
    def acting_bot_id(self) -> UUID | None:
        return self.bot_id


class PersonalEvent(Event):
    user_id: UUID


class ReplyReaction(BotEvent):
    store_unmatched: ClassVar[bool] = False
    request_id: UUID
    actor_id: str
    emoji: str
    added: bool


class Conversational(Event):
    isolated: bool = False
    subscription_ids: frozenset[UUID] | None = None
    background: ClassVar[bool] = False
    starts_workflows: ClassVar[bool] = False

    @property
    def starts_turn(self) -> bool:
        return True

    @property
    @abstractmethod
    def conversation_key(self) -> str: ...

    @property
    @abstractmethod
    def actor_id(self) -> str: ...

    @property
    @abstractmethod
    def memory_actor_id(self) -> str: ...

    @property
    @abstractmethod
    def author_bot_id(self) -> UUID | None: ...
