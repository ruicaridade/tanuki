from abc import abstractmethod
from collections.abc import AsyncIterator
from typing import Protocol

from tanuki.models.bot import Bot
from tanuki.schema.harness import (
    HarnessFunction,
    HarnessMemoryState,
    HarnessState,
    HarnessStreamEvent,
    HarnessToolResult,
)


class HarnessTurnProtocol(Protocol):
    @abstractmethod
    def send_text(
        self,
        *,
        bot: Bot,
        session_id: str,
        actor_id: str,
        system_prompt: str,
        functions: list[HarnessFunction],
        text: str,
    ) -> AsyncIterator[HarnessStreamEvent]: ...

    @abstractmethod
    def send_tool_results(
        self,
        *,
        bot: Bot,
        session_id: str,
        actor_id: str,
        system_prompt: str,
        functions: list[HarnessFunction],
        results: list[HarnessToolResult],
    ) -> AsyncIterator[HarnessStreamEvent]: ...


class HarnessProvisionProtocol(Protocol):
    @abstractmethod
    async def create_harness(self, bot: Bot) -> HarnessState: ...

    @abstractmethod
    async def update_harness(self, bot: Bot) -> HarnessState: ...

    @abstractmethod
    async def get_harness(self, bot: Bot) -> HarnessState: ...

    @abstractmethod
    async def needs_update(self, bot: Bot) -> bool: ...

    @abstractmethod
    async def delete_harness(self, harness_id: str) -> None: ...

    @abstractmethod
    async def create_memory(self, bot: Bot) -> HarnessMemoryState: ...

    @abstractmethod
    async def get_memory(self, memory_id: str) -> HarnessMemoryState: ...

    @abstractmethod
    async def delete_memory(self, memory_id: str) -> None: ...
