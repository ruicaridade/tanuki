from abc import abstractmethod
from collections.abc import AsyncIterator
from typing import Protocol

from tanuki.models.bot import Bot
from tanuki.plugins.capabilities.memory.schema import TranscriptExcerpt, TranscriptMatch
from tanuki.plugins.capabilities.memory.snapshot import MemoryQuery, MemoryResult, MessageRow, ReactionRow


class SnapshotReaderProtocol(Protocol):
    @abstractmethod
    async def read(
        self, *, query: MemoryQuery, records: AsyncIterator[MessageRow | ReactionRow]
    ) -> MemoryResult: ...


class MemoryRecallProtocol(Protocol):
    @abstractmethod
    async def query(self, bot: Bot, memory_actor_id: str, query: MemoryQuery) -> MemoryResult: ...

    @abstractmethod
    async def search(
        self, bot: Bot, memory_actor_id: str, query: str, limit: int
    ) -> list[TranscriptMatch]: ...

    @abstractmethod
    async def read(
        self, bot: Bot, memory_actor_id: str, session_id: str, start: int, count: int
    ) -> TranscriptExcerpt: ...
