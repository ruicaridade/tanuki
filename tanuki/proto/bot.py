from abc import abstractmethod
from typing import Protocol
from uuid import UUID

from tanuki.models.bot import Bot
from tanuki.schema.bot import BotCreate, BotMessageCreate, BotMessageDetail, BotPatch, BotProfilePatch
from tanuki.schema.harness import HarnessFunction, HarnessToolCall, HarnessToolResult
from tanuki.schema.turn import TurnReply
from tanuki.tools.base import ToolContext


class BotRegistryProtocol(Protocol):
    @abstractmethod
    async def list_bots(self) -> list[Bot]: ...

    @abstractmethod
    async def get_bot(self, name: str) -> Bot: ...

    @abstractmethod
    async def find_bot(self, bot_id: UUID) -> Bot | None: ...

    @abstractmethod
    async def create_bot(self, draft: BotCreate) -> Bot: ...

    @abstractmethod
    async def update_bot(self, bot: Bot, changes: BotPatch) -> Bot: ...

    @abstractmethod
    async def update_profile(self, bot: Bot, profile: BotProfilePatch) -> Bot: ...

    @abstractmethod
    async def delete_bot(self, bot: Bot) -> None: ...

    @abstractmethod
    async def ensure_ready(self, bot: Bot) -> None: ...


class BotProvisionProtocol(Protocol):
    @abstractmethod
    async def sync_builtins(self) -> None: ...

    @abstractmethod
    async def provision(self, bot: Bot) -> None: ...

    @abstractmethod
    async def remove_harness(self, harness_id: str) -> None: ...

    @abstractmethod
    async def remove_memory(self, memory_id: str) -> None: ...

    @abstractmethod
    async def reconcile_harnesses(self) -> None: ...

    @abstractmethod
    async def refresh_harness(self, bot_id: UUID) -> bool: ...

    @abstractmethod
    async def refresh_memory(self, bot_id: UUID) -> bool: ...


class BotToolProtocol(Protocol):
    @abstractmethod
    def describe(self, context: ToolContext) -> list[HarnessFunction]: ...

    @abstractmethod
    async def run_tool(self, context: ToolContext, call: HarnessToolCall) -> HarnessToolResult: ...


class BotConversationProtocol(Protocol):
    @abstractmethod
    async def send_message(self, bot: Bot, message: BotMessageCreate) -> BotMessageDetail: ...


class BotTurnProtocol(Protocol):
    @abstractmethod
    async def take_turn(self, context: ToolContext, system_context: str, text: str) -> TurnReply: ...
