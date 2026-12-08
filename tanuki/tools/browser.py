from tanuki.errors.browser import BrowserActionError
from tanuki.proto.agent import BrowserSessionProtocol
from tanuki.schema.browser import BrowserClick, BrowserKey, BrowserNavigate, BrowserPage, BrowserType
from tanuki.schema.tool import ToolImage
from tanuki.tools.base import Tool, ToolContext, ToolScope, tool


class BrowserTool(Tool):
    @tool(
        "Open a URL in your browser. Returns the page's accessibility snapshot, where [ref=...] marks "
        "elements you can click or type into.",
        scope=ToolScope.BROWSER,
    )
    async def browse(self, context: ToolContext, target: BrowserNavigate) -> BrowserPage:
        return await _session(context=context).navigate(url=str(target.url))

    @tool("Read the current page's snapshot again, as after it changed on its own.", scope=ToolScope.BROWSER)
    async def read_page(self, context: ToolContext) -> BrowserPage:
        return await _session(context=context).read()

    @tool("Click an element by its ref. Returns the page after the click.", scope=ToolScope.BROWSER)
    async def click(self, context: ToolContext, target: BrowserClick) -> BrowserPage:
        return await _session(context=context).click(ref=target.ref)

    @tool(
        "Replace the text in an input by its ref, optionally pressing Enter. Returns the page afterwards.",
        scope=ToolScope.BROWSER,
    )
    async def type_text(self, context: ToolContext, entry: BrowserType) -> BrowserPage:
        return await _session(context=context).type(ref=entry.ref, text=entry.text, submit=entry.submit)

    @tool("Press a key or chord on the page. Returns the page afterwards.", scope=ToolScope.BROWSER)
    async def press_key(self, context: ToolContext, press: BrowserKey) -> BrowserPage:
        return await _session(context=context).press(key=press.key)

    @tool("Go back to the previous page.", scope=ToolScope.BROWSER)
    async def go_back(self, context: ToolContext) -> BrowserPage:
        return await _session(context=context).back()

    @tool(
        "Take a screenshot of the visible page, for layouts, images or charts the snapshot can't describe.",
        scope=ToolScope.BROWSER,
    )
    async def screenshot(self, context: ToolContext) -> ToolImage:
        return await _session(context=context).screenshot()


def _session(context: ToolContext) -> BrowserSessionProtocol:
    if context.browser is None:
        raise BrowserActionError("this bot has no browser")

    return context.browser
