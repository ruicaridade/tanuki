from abc import abstractmethod
from collections.abc import Sequence
from datetime import datetime
from typing import Protocol
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import BotTurnCompleted
from tanuki.schema.invocation import ArchivedEvent, InvocationClaim, InvocationPlan


class EventStoreProtocol(Protocol):
    @abstractmethod
    async def append(
        self, db: AsyncSession, events: Sequence[Event], available_at: datetime | None = None
    ) -> None: ...

    @abstractmethod
    async def claim(self, db: AsyncSession) -> InvocationClaim | None: ...

    @abstractmethod
    async def complete(self, db: AsyncSession, claim: InvocationClaim) -> None: ...

    @abstractmethod
    async def retry(
        self, db: AsyncSession, claim: InvocationClaim, reason: str, available_at: datetime
    ) -> None: ...

    @abstractmethod
    async def fail(self, db: AsyncSession, claim: InvocationClaim, reason: str) -> None: ...

    @abstractmethod
    async def take_archivable(
        self, db: AsyncSession, before: datetime, limit: int
    ) -> list[ArchivedEvent]: ...

    @abstractmethod
    async def forget(self, db: AsyncSession, event_ids: Sequence[UUID]) -> None: ...


class EventLookupProtocol(Protocol):
    @abstractmethod
    async def get_event(self, db: AsyncSession, event_id: UUID) -> Event | None: ...

    @abstractmethod
    async def find_event(self, db: AsyncSession, key: str) -> Event | None: ...

    @abstractmethod
    async def exists_caused(
        self, db: AsyncSession, causation_id: UUID, event_types: Sequence[str]
    ) -> bool: ...

    @abstractmethod
    async def exists_bot_turn(self, db: AsyncSession, bot_id: UUID, conversation_key: str) -> bool: ...

    @abstractmethod
    async def find_last_turn(
        self, db: AsyncSession, bot_id: UUID, conversation_key: str
    ) -> BotTurnCompleted | None: ...


class EventMatchProtocol(Protocol):
    @abstractmethod
    async def match(self, db: AsyncSession, event: Event) -> list[InvocationPlan]: ...


class EventSinkProtocol(Protocol):
    @abstractmethod
    async def emit(self, event: Event, available_at: datetime | None = None) -> None: ...


class ColdStorageProtocol(Protocol):
    @abstractmethod
    async def archive(self, events: Sequence[ArchivedEvent]) -> None: ...
