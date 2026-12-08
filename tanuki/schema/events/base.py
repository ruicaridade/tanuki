from abc import abstractmethod
from datetime import datetime
from typing import ClassVar
from uuid import UUID, uuid7

from pydantic import ConfigDict, Field

from tanuki.lib.clock import utc_now
from tanuki.schema.base import Schema

EVENT_TYPES: dict[str, type[Event]] = {}


class Event(Schema):
    model_config = ConfigDict(frozen=True, extra="forbid")

    type: ClassVar[str]
    store_unmatched: ClassVar[bool] = True

    id: UUID = Field(default_factory=uuid7)
    key: str | None = None
    occurred_at: datetime = Field(default_factory=utc_now)
    causation_id: UUID | None = None
    correlation_id: UUID | None = None
    trace_parent: str | None = None
    hops: int = 0

    def __init_subclass__(cls) -> None:
        super().__init_subclass__()
        event_type = cls.__dict__.get("type")

        if isinstance(event_type, str):
            EVENT_TYPES[event_type] = cls

    @property
    def dedupe_key(self) -> str:
        return self.key or f"{self.type}:{self.id}"

    @property
    def chain_id(self) -> UUID:
        return self.correlation_id or self.id


class Conversational(Event):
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


def parse_event(event_type: str, payload: object) -> Event:
    return EVENT_TYPES[event_type].model_validate(payload)
