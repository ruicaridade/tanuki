from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from pathlib import Path
from typing import ClassVar, override

from fastapi import APIRouter
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.hooks import HookContext, hook
from tanuki.lib.memory import PUBLIC_MEMORY_ACTOR
from tanuki.lib.plugin import Plugin, PluginTurn
from tanuki.lib.prompts import render, template_environment
from tanuki.plugins.dashboard.schema import DashboardAssets
from tanuki.plugins.memory.router import router
from tanuki.plugins.memory.schema import PLUGIN_NAME
from tanuki.plugins.memory.service import MemoryService
from tanuki.plugins.memory.tools import MemoryTool
from tanuki.schema.events.bot import BotDeleted
from tanuki.tools.base import ToolContext

TEMPLATE = template_environment(directory=Path(__file__).resolve().parent / "prompts").get_template(
    "memory.md.j2"
)
RECALL_TOOLS = frozenset(MemoryTool.specs)


class MemoryPlugin(Plugin):
    name: ClassVar[str] = PLUGIN_NAME

    def dashboard_assets(self) -> DashboardAssets:
        return DashboardAssets(directory=Path(__file__).parent / "dist")

    @override
    def routers(self) -> list[APIRouter]:
        return [router]

    @asynccontextmanager
    @override
    async def turn(self, db: AsyncSession, context: ToolContext) -> AsyncGenerator[PluginTurn]:
        memory = MemoryService(db=db, recall_tools=RECALL_TOOLS)
        turn = PluginTurn(
            tools=[MemoryTool(memory=memory)],
            instructions=render(
                template=TEMPLATE,
                search=MemoryTool.search_memory.__name__,
                read=MemoryTool.read_conversation.__name__,
                public=context.memory_actor_id == PUBLIC_MEMORY_ACTOR,
            ),
        )

        yield turn

        await memory.record(
            bot=context.bot,
            session_id=context.session_id,
            memory_actor_id=context.memory_actor_id,
            messages=turn.messages,
        )

    @hook(BotDeleted, name="forget_bot")
    async def forget_bot(self, event: BotDeleted, context: HookContext) -> None:
        await MemoryService(db=context.db, recall_tools=RECALL_TOOLS).forget_bot(bot_id=event.bot_id)
