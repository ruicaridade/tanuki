from abc import abstractmethod
from typing import Protocol

from pydantic_ai.messages import ModelMessage
from pydantic_ai.workspaces import WorkspaceBackend

from tanuki.lib.models import BotModel
from tanuki.models.bot import Bot
from tanuki.models.session import BotSession
from tanuki.schema.browser import BrowserPage
from tanuki.schema.tool import ToolImage
from tanuki.schema.transcript import TranscriptExcerpt, TranscriptMatch


class ModelCatalogProtocol(Protocol):
    @abstractmethod
    def model(self, bot: Bot) -> BotModel: ...


class SandboxProtocol(Protocol):
    @abstractmethod
    async def attach(self, workspace_id: str | None) -> WorkspaceBackend: ...

    @abstractmethod
    def workspace_id(self, backend: WorkspaceBackend) -> str | None: ...

    @abstractmethod
    def facts(self) -> list[str]: ...


class BrowserSessionProtocol(Protocol):
    @abstractmethod
    def browser_id(self) -> str | None: ...

    @abstractmethod
    async def navigate(self, url: str) -> BrowserPage: ...

    @abstractmethod
    async def read(self) -> BrowserPage: ...

    @abstractmethod
    async def click(self, ref: str) -> BrowserPage: ...

    @abstractmethod
    async def type(self, ref: str, text: str, submit: bool) -> BrowserPage: ...

    @abstractmethod
    async def press(self, key: str) -> BrowserPage: ...

    @abstractmethod
    async def back(self) -> BrowserPage: ...

    @abstractmethod
    async def screenshot(self) -> ToolImage: ...

    @abstractmethod
    async def close(self) -> None: ...


class BrowserProtocol(Protocol):
    @abstractmethod
    def attach(self, browser_id: str | None) -> BrowserSessionProtocol: ...

    @abstractmethod
    def facts(self) -> list[str]: ...


class TranscriptStoreProtocol(Protocol):
    @abstractmethod
    async def open_session(self, bot: Bot, session_id: str, memory_actor_id: str) -> BotSession: ...

    @abstractmethod
    async def record(
        self,
        session: BotSession,
        messages: list[ModelMessage],
        context: list[ModelMessage],
        workspace_id: str | None,
        browser_id: str | None,
    ) -> None: ...


class TranscriptSearchProtocol(Protocol):
    @abstractmethod
    async def search(
        self, bot: Bot, memory_actor_id: str, query: str, limit: int
    ) -> list[TranscriptMatch]: ...

    @abstractmethod
    async def read(
        self, bot: Bot, memory_actor_id: str, session_id: str, start: int, count: int
    ) -> TranscriptExcerpt: ...
