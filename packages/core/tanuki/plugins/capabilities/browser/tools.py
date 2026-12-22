from typing import ClassVar

from tanuki.plugins.capabilities.browser.schema import (
    PLUGIN_NAME,
    BrowserClick,
    BrowserKey,
    BrowserNavigate,
    BrowserPage,
    BrowserType,
)
from tanuki.plugins.capabilities.browser.service import AgentCoreBrowserSession
from tanuki.schema.tool import ToolImage
from tanuki.tools.base import Tool, tool


class BrowserTool(Tool):
    plugin: ClassVar[str] = PLUGIN_NAME

    def __init__(self, session: AgentCoreBrowserSession) -> None:
        self.session = session

    @tool(
        "Open a URL in your browser. Returns the page's accessibility snapshot, where [ref=...] marks "
        "elements you can click or type into."
    )
    async def browse(self, target: BrowserNavigate) -> BrowserPage:
        return await self.session.navigate(url=str(target.url))

    @tool("Read the current page's snapshot again, as after it changed on its own.")
    async def read_page(self) -> BrowserPage:
        return await self.session.read()

    @tool("Click an element by its ref. Returns the page after the click.")
    async def click(self, target: BrowserClick) -> BrowserPage:
        return await self.session.click(ref=target.ref)

    @tool("Replace the text in an input by its ref, optionally pressing Enter. Returns the page afterwards.")
    async def type_text(self, entry: BrowserType) -> BrowserPage:
        return await self.session.type(ref=entry.ref, text=entry.text, submit=entry.submit)

    @tool("Press a key or chord on the page. Returns the page afterwards.")
    async def press_key(self, press: BrowserKey) -> BrowserPage:
        return await self.session.press(key=press.key)

    @tool("Go back to the previous page.")
    async def go_back(self) -> BrowserPage:
        return await self.session.back()

    @tool("Take a screenshot of the visible page, for layouts, images or charts the snapshot can't describe.")
    async def screenshot(self) -> ToolImage:
        return await self.session.screenshot()
