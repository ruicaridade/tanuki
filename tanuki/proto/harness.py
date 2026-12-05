from abc import abstractmethod
from collections.abc import AsyncIterator
from typing import Protocol

from tanuki.models.bot import Bot
from tanuki.schema.bot import BotChannel
from tanuki.schema.harness import HarnessState, HarnessStreamEvent, HarnessToolResult


class HarnessTurnProtocol(Protocol):
    @abstractmethod
    def send_text(
        self,
        *,
        bot: Bot,
        session_id: str,
        actor_id: str,
        system_prompt: str,
        channel: BotChannel,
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
        channel: BotChannel,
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
    async def delete_harness(self, bot: Bot) -> None: ...
