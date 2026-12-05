from abc import abstractmethod
from typing import Protocol

from tanuki.models.bot import Bot
from tanuki.schema.bot import (
    BotChannel,
    BotCreate,
    BotMessageCreate,
    BotMessageDetail,
    BotPatch,
    BotProfilePatch,
)
from tanuki.schema.delivery import EventReply
from tanuki.schema.harness import HarnessToolCall, HarnessToolResult


class BotRegistryProtocol(Protocol):
    @abstractmethod
    async def list_bots(self) -> list[Bot]: ...

    @abstractmethod
    async def get_bot(self, name: str) -> Bot: ...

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

    @abstractmethod
    async def sync_builtins(self) -> None: ...


class BotPromptProtocol(Protocol):
    @abstractmethod
    async def compose_prompt(self, bot: Bot, context: str | None = None) -> str: ...


class BotToolProtocol(Protocol):
    @abstractmethod
    async def run_tool(
        self, bot: Bot, session_id: str, channel: BotChannel, call: HarnessToolCall
    ) -> HarnessToolResult: ...


class BotConversationProtocol(Protocol):
    @abstractmethod
    async def send_message(self, bot: Bot, message: BotMessageCreate) -> BotMessageDetail: ...


class BotEventConversationProtocol(Protocol):
    @abstractmethod
    async def answer_event(
        self, bot: Bot, session_id: str, actor_id: str, context: str, text: str
    ) -> EventReply: ...
