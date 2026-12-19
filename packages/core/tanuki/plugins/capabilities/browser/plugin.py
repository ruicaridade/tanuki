from collections.abc import AsyncGenerator, Mapping
from contextlib import asynccontextmanager
from pathlib import Path
from typing import ClassVar, override

from aiobotocore.config import AioConfig
from aiobotocore.session import AioSession
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.hooks import HookContext, hook
from tanuki.lib.plugin import Plugin, PluginTurn
from tanuki.lib.prompts import render, template_environment
from tanuki.lib.runtime import TanukiRuntime
from tanuki.plugins.capabilities.browser import queries
from tanuki.plugins.capabilities.browser.proto import BrowserProtocol
from tanuki.plugins.capabilities.browser.schema import PLUGIN_NAME
from tanuki.plugins.capabilities.browser.service import AgentCoreBrowser
from tanuki.plugins.capabilities.browser.settings import BrowserSettings
from tanuki.plugins.capabilities.browser.tools import BrowserTool
from tanuki.schema.events.bot import BotDeleted
from tanuki.tools.base import ToolContext

TEMPLATE = template_environment(directory=Path(__file__).resolve().parent / "prompts").get_template(
    "browser.md.j2"
)


class BrowserPlugin(Plugin):
    permissions = BrowserTool.permissions
    name: ClassVar[str] = PLUGIN_NAME
    bot_tools: ClassVar[Mapping[str, str]] = {
        PLUGIN_NAME: "a web browser to open pages, click, type and take screenshots"
    }
    backend: BrowserProtocol | None = None

    @asynccontextmanager
    @override
    async def lifespan(self, runtime: TanukiRuntime) -> AsyncGenerator[None]:
        settings = BrowserSettings()
        aws = AioSession()

        async with aws.create_client(
            "bedrock-agentcore",
            config=AioConfig(read_timeout=runtime.settings.turn_timeout),
        ) as client:
            self.backend = AgentCoreBrowser(
                client=client,
                aws=aws,
                identifier=settings.identifier,
                timeout=settings.timeout,
                action_timeout=settings.action_timeout,
                navigation_timeout=settings.navigation_timeout,
                snapshot_limit=settings.snapshot_limit,
            )

            try:
                yield
            finally:
                self.backend = None

    @asynccontextmanager
    @override
    async def turn(self, db: AsyncSession, context: ToolContext) -> AsyncGenerator[PluginTurn]:
        if PLUGIN_NAME not in context.bot.tools:
            yield PluginTurn()
            return

        if self.backend is None:
            raise PluginRegistrationError(f"plugin {self.name!r} hasn't started")

        known = await queries.exists_browser_session(db=db, session_id=context.session_id)
        stored = await queries.get_browser_session(db=db, session_id=context.session_id) if known else None
        session = self.backend.attach(browser_id=None if stored is None else stored.browser_id)

        try:
            yield PluginTurn(
                tools=[BrowserTool(session=session)],
                instructions=render(template=TEMPLATE, facts=self.backend.facts()),
            )

            if (browser_id := session.browser_id()) is not None:
                await queries.update_browser_session(
                    db=db, session_id=context.session_id, bot_id=context.bot.id, browser_id=browser_id
                )
        finally:
            await session.close()

    @hook(BotDeleted, name="forget_sessions")
    async def forget_sessions(self, event: BotDeleted, context: HookContext) -> None:
        await queries.delete_browser_sessions(db=context.db, bot_id=event.bot_id)
