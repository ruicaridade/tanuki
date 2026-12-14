from abc import abstractmethod
from typing import Protocol

from tanuki.models.bot import Bot
from tanuki.plugins.memory.schema import TranscriptExcerpt, TranscriptMatch


class MemoryRecallProtocol(Protocol):
    @abstractmethod
    async def search(
        self, bot: Bot, memory_actor_id: str, query: str, limit: int
    ) -> list[TranscriptMatch]: ...

    @abstractmethod
    async def read(
        self, bot: Bot, memory_actor_id: str, session_id: str, start: int, count: int
    ) -> TranscriptExcerpt: ...
