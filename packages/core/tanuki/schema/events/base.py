from abc import abstractmethod
from datetime import datetime
from typing import ClassVar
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


class PersonalEvent(Event):
    user_id: UUID


class ReplyReaction(Event):
    store_unmatched: ClassVar[bool] = False
    bot_id: UUID
    request_id: UUID
    actor_id: str
    emoji: str
    added: bool


class Conversational(Event):
    isolated: bool = False
    background: ClassVar[bool] = False

    @property
    def isolated_output_type(self) -> type[Schema] | None:
        return None

    @property
    def isolated_model_id(self) -> str | None:
        return None

    @property
    def workflow_only(self) -> bool:
        return False

    subscription_ids: frozenset[UUID] | None = None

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
