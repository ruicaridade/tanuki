from abc import abstractmethod
from typing import Protocol

from tanuki.plugins.capabilities.browser.schema import BrowserPage
from tanuki.schema.tool import ToolImage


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
