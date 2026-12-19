from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from pathlib import Path
from typing import Annotated, ClassVar, override

from fastapi import APIRouter, Depends
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.hooks import HookContext, hook
from tanuki.lib.injection import inject
from tanuki.lib.memory import PUBLIC_MEMORY_ACTOR
from tanuki.lib.plugin import Plugin, PluginTurn
from tanuki.lib.prompts import render, template_environment
from tanuki.lib.state import CurrentRuntime, Database
from tanuki.plugins.capabilities.memory import queries
from tanuki.plugins.capabilities.memory.proto import SnapshotReaderProtocol
from tanuki.plugins.capabilities.memory.reader import SnapshotReader
from tanuki.plugins.capabilities.memory.router import router
from tanuki.plugins.capabilities.memory.schema import PLUGIN_NAME
from tanuki.plugins.capabilities.memory.service import MemoryService
from tanuki.plugins.capabilities.memory.tools import MemoryTool
from tanuki.plugins.interfaces.dashboard.schema import DashboardAssets
from tanuki.schema.events.base import ReplyReaction
from tanuki.schema.events.bot import BotDeleted, BotTurnRequested
from tanuki.tools.base import ToolContext

TEMPLATE = template_environment(directory=Path(__file__).resolve().parent / "prompts").get_template(
    "memory.md.j2"
)
RECALL_TOOLS = frozenset(MemoryTool.specs)


async def get_reader(runtime: CurrentRuntime) -> SnapshotReaderProtocol:
    return runtime.plugin_registry.plugin(kind=MemoryPlugin).reader


SnapshotReaderDep = Annotated[SnapshotReaderProtocol, Depends(get_reader)]


async def get_memory(db: Database, reader: SnapshotReaderDep) -> MemoryService:
    return MemoryService(db=db, recall_tools=RECALL_TOOLS, reader=reader)


class MemoryPlugin(Plugin):
    permissions = MemoryTool.permissions
    name: ClassVar[str] = PLUGIN_NAME

    def __init__(self) -> None:
        self.reader = SnapshotReader()

    def dashboard_assets(self) -> DashboardAssets:
        return DashboardAssets(directory=Path(__file__).parent / "dist")

    @override
    def routers(self) -> list[APIRouter]:
        return [router]

    @asynccontextmanager
    @override
    async def turn(self, db: AsyncSession, context: ToolContext) -> AsyncGenerator[PluginTurn]:
        async with inject(provider=get_memory, runtime=self.runtime, events=context.events) as memory:
            turn = PluginTurn(
                tools=[MemoryTool(memory=memory)],
                instructions=render(
                    template=TEMPLATE,
                    search=MemoryTool.search_memory.__name__,
                    read=MemoryTool.read_conversation.__name__,
                    describe=MemoryTool.describe_memory.__name__,
                    query=MemoryTool.query_memory.__name__,
                    public=context.memory_actor_id == PUBLIC_MEMORY_ACTOR,
                ),
            )

            yield turn

            cause = context.events.cause
            await memory.record(
                bot=context.bot,
                session_id=context.session_id,
                memory_actor_id=context.memory_actor_id,
                messages=turn.messages,
                reply_to_request_id=cause.id if isinstance(cause, BotTurnRequested) else None,
            )

    @hook(ReplyReaction, name="remember_reaction")
    async def remember_reaction(self, event: ReplyReaction, context: HookContext) -> None:
        await queries.create_memory_reaction(db=context.db, event=event)

    @hook(BotDeleted, name="forget_bot")
    async def forget_bot(self, event: BotDeleted, context: HookContext) -> None:
        await queries.delete_memory_messages(db=context.db, bot_id=event.bot_id)
