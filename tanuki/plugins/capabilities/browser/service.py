import asyncio
from collections.abc import Awaitable
from contextlib import suppress
from typing import TYPE_CHECKING, override
from urllib.parse import urlsplit, urlunsplit

from aiobotocore.session import AioSession
from botocore.auth import SigV4Auth
from botocore.awsrequest import AWSRequest
from botocore.exceptions import ClientError
from playwright.async_api import Browser, Locator, Page, Playwright, async_playwright
from playwright.async_api import Error as PlaywrightError

from tanuki.plugins.capabilities.browser.errors import BrowserActionError
from tanuki.plugins.capabilities.browser.proto import BrowserProtocol, BrowserSessionProtocol
from tanuki.plugins.capabilities.browser.schema import BrowserPage
from tanuki.schema.tool import ToolImage

if TYPE_CHECKING:
    from types_aiobotocore_bedrock_agentcore import BedrockAgentCoreClient

SIGNING_SERVICE = "bedrock-agentcore"
MISSING_RESOURCE = "ResourceNotFoundException"
READY = "READY"
SECONDS_PER_MINUTE = 60
MILLISECONDS = 1000
SCREENSHOT_MEDIA_TYPE = "image/png"
BLANK_PAGE = "about:blank"
STALE_REF = "Invalid frame in aria-ref"
SIGNED_HEADERS = ("authorization", "x-amz-date", "x-amz-security-token")


class AgentCoreBrowser(BrowserProtocol):
    def __init__(
        self,
        *,
        client: BedrockAgentCoreClient,
        aws: AioSession,
        identifier: str,
        timeout: int,
        action_timeout: float,
        navigation_timeout: float,
        snapshot_limit: int,
    ) -> None:
        self.client = client
        self.aws = aws
        self.identifier = identifier
        self.timeout = timeout
        self.action_timeout = action_timeout * MILLISECONDS
        self.navigation_timeout = navigation_timeout * MILLISECONDS
        self.snapshot_limit = snapshot_limit

    @override
    def attach(self, browser_id: str | None) -> BrowserSessionProtocol:
        return AgentCoreBrowserSession(browser=self, session_id=browser_id)

    @override
    def facts(self) -> list[str]:
        return [
            "Your browser runs in the cloud, one per conversation, and keeps its pages between turns.",
            f"It ends at most {self.timeout // SECONDS_PER_MINUTE} minutes after it starts.",
            "Act on elements by the refs in the latest snapshot; refs change when the page does.",
        ]

    async def endpoint(self, session_id: str | None) -> tuple[str, str]:
        if session_id is not None and (live := await self._live_endpoint(session_id=session_id)) is not None:
            return session_id, live

        started = await self.client.start_browser_session(
            browserIdentifier=self.identifier, sessionTimeoutSeconds=self.timeout
        )
        return started["sessionId"], started["streams"]["automationStream"]["streamEndpoint"]

    async def signed_headers(self, endpoint: str) -> dict[str, str]:
        credentials = await self.aws.get_credentials()

        if credentials is None:
            raise BrowserActionError("no AWS credentials are available for the browser")

        frozen = await credentials.get_frozen_credentials()
        parts = urlsplit(endpoint)
        request = AWSRequest(
            method="GET",
            url=urlunsplit(("https", parts.netloc, parts.path, parts.query, "")),
            headers={"host": parts.netloc},
        )
        SigV4Auth(
            credentials=frozen, service_name=SIGNING_SERVICE, region_name=self.client.meta.region_name
        ).add_auth(request=request)
        return {name: value for name, value in request.headers.items() if name.lower() in SIGNED_HEADERS}

    async def _live_endpoint(self, session_id: str) -> str | None:
        try:
            response = await self.client.get_browser_session(
                browserIdentifier=self.identifier, sessionId=session_id
            )
        except ClientError as error:
            if error.response.get("Error", {}).get("Code") == MISSING_RESOURCE:
                return None
            raise

        if response["status"] != READY:
            return None

        return response["streams"]["automationStream"]["streamEndpoint"]


class AgentCoreBrowserSession(BrowserSessionProtocol):
    def __init__(self, browser: AgentCoreBrowser, session_id: str | None) -> None:
        self.browser = browser
        self.session_id = session_id
        self.lock = asyncio.Lock()
        self.playwright: Playwright | None = None
        self.connection: Browser | None = None
        self.page: Page | None = None
        self.visited: list[str] = []

    @override
    def browser_id(self) -> str | None:
        return self.session_id

    @override
    async def navigate(self, url: str) -> BrowserPage:
        async with self.lock:
            page = await self._open()
            await _act(
                action=page.goto(url, wait_until="domcontentloaded", timeout=self.browser.navigation_timeout)
            )
            return await self._snapshot(page=page)

    @override
    async def read(self) -> BrowserPage:
        async with self.lock:
            return await self._snapshot(page=await self._open())

    @override
    async def click(self, ref: str) -> BrowserPage:
        async with self.lock:
            page = await self._open()
            await _act(action=(await _element(page=page, ref=ref)).click())
            return await self._settled(page=page)

    @override
    async def type(self, ref: str, text: str, submit: bool) -> BrowserPage:
        async with self.lock:
            page = await self._open()
            element = await _element(page=page, ref=ref)
            await _act(action=element.fill(text))

            if submit:
                await _act(action=element.press("Enter"))

            return await self._settled(page=page)

    @override
    async def press(self, key: str) -> BrowserPage:
        async with self.lock:
            page = await self._open()
            await _act(action=page.keyboard.press(key))
            return await self._settled(page=page)

    @override
    async def back(self) -> BrowserPage:
        async with self.lock:
            page = await self._open()

            earlier = self.visited[:-1]

            if not earlier:
                raise BrowserActionError("there is no earlier page to go back to")

            previous = earlier[-1]
            self.visited = earlier[:-1]
            await _act(
                action=page.goto(
                    previous, wait_until="domcontentloaded", timeout=self.browser.navigation_timeout
                )
            )
            return await self._snapshot(page=page)

    @override
    async def screenshot(self) -> ToolImage:
        async with self.lock:
            page = await self._open()
            data = await _act(action=page.screenshot(type="png"))
            return ToolImage(data=data, media_type=SCREENSHOT_MEDIA_TYPE)

    @override
    async def close(self) -> None:
        async with self.lock:
            if self.connection is not None:
                with suppress(PlaywrightError):
                    await self.connection.close()

            if self.playwright is not None:
                await self.playwright.stop()

            self.connection = None
            self.playwright = None
            self.page = None

    async def _settled(self, page: Page) -> BrowserPage:
        with suppress(PlaywrightError):
            await page.wait_for_load_state("domcontentloaded", timeout=self.browser.action_timeout)

        return await self._snapshot(page=page)

    async def _snapshot(self, page: Page) -> BrowserPage:
        if page.url != BLANK_PAGE and (not self.visited or self.visited[-1] != page.url):
            self.visited.append(page.url)

        return await _snapshot(page=page, limit=self.browser.snapshot_limit)

    async def _open(self) -> Page:
        if self.page is not None and not self.page.is_closed():
            return self.page

        self.session_id, endpoint = await self.browser.endpoint(session_id=self.session_id)
        headers = await self.browser.signed_headers(endpoint=endpoint)

        if self.playwright is None:
            self.playwright = await async_playwright().start()

        self.connection = await _act(
            action=self.playwright.chromium.connect_over_cdp(endpoint, headers=headers)
        )
        context = (
            self.connection.contexts[0] if self.connection.contexts else await self.connection.new_context()
        )
        stale = list(context.pages)
        self.page = await context.new_page()
        self.page.set_default_timeout(self.browser.action_timeout)
        resume = next((page.url for page in reversed(stale) if page.url != BLANK_PAGE), None)

        for page in stale:
            await page.close()

        if resume is not None:
            await _act(
                action=self.page.goto(
                    resume, wait_until="domcontentloaded", timeout=self.browser.navigation_timeout
                )
            )

        return self.page


async def _act[Result](action: Awaitable[Result]) -> Result:
    try:
        return await action
    except PlaywrightError as error:
        if STALE_REF in error.message:
            raise BrowserActionError(
                "the page changed since that snapshot; call read_page for fresh refs"
            ) from error

        raise BrowserActionError(error.message) from error


async def _element(page: Page, ref: str) -> Locator:
    element = page.locator(f"aria-ref={ref}")

    if await _act(action=element.count()) == 0:
        raise BrowserActionError(f"no element has ref {ref}; call read_page for fresh refs")

    return element


async def _snapshot(page: Page, limit: int) -> BrowserPage:
    snapshot = await _act(action=page.aria_snapshot(mode="ai"))
    return BrowserPage(
        url=page.url,
        title=await _act(action=page.title()),
        snapshot=snapshot[:limit],
        truncated=len(snapshot) > limit,
    )
