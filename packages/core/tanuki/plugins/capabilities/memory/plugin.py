from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from pathlib import Path
from typing import Annotated, ClassVar, override

from fastapi import APIRouter, Depends
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.plugin import (
    PUBLIC_MEMORY_ACTOR,
    BotDeleted,
    BotTurnRequested,
    DashboardAssets,
    DashboardFrontend,
    Database,
    HookContext,
    Plugin,
    PluginContext,
    PluginTurn,
    ReplyReaction,
    ToolContext,
    hook,
    render,
    resource,
    template_environment,
)
from tanuki.plugins.capabilities.memory import queries
from tanuki.plugins.capabilities.memory.reader import SnapshotReader
from tanuki.plugins.capabilities.memory.router import router
from tanuki.plugins.capabilities.memory.schema import PLUGIN_NAME
from tanuki.plugins.capabilities.memory.service import MemoryService
from tanuki.plugins.capabilities.memory.tools import MemoryTool

TEMPLATE = template_environment(directory=Path(__file__).resolve().parent / "prompts").get_template(
    "memory.md.j2"
)
RECALL_TOOLS = frozenset(MemoryTool.specs)


SnapshotReaderDep = Annotated[SnapshotReader, Depends(resource(kind=SnapshotReader))]


async def get_memory(db: Database, reader: SnapshotReaderDep) -> MemoryService:
    return MemoryService(db=db, recall_tools=RECALL_TOOLS, reader=reader)


class MemoryPlugin(Plugin, DashboardFrontend):
    permissions = MemoryTool.permissions
    name: ClassVar[str] = PLUGIN_NAME

    @asynccontextmanager
    @override
    async def lifespan(self, tanuki: PluginContext) -> AsyncGenerator[SnapshotReader]:
        yield SnapshotReader()

    @override
    def dashboard_assets(self) -> DashboardAssets:
        return DashboardAssets(directory=Path(__file__).parent / "dist")

    @override
    def routers(self) -> list[APIRouter]:
        return [router]

    @asynccontextmanager
    @override
    async def turn(self, db: AsyncSession, context: ToolContext) -> AsyncGenerator[PluginTurn]:
        async with self.inject(provider=get_memory, events=context.events) as memory:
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

    @hook(ReplyReaction, name="remember_reaction", silent_failure=True)
    async def remember_reaction(self, event: ReplyReaction, context: HookContext) -> None:
        await queries.create_memory_reaction(db=context.db, event=event)

    @hook(BotDeleted, name="forget_bot")
    async def forget_bot(self, event: BotDeleted, context: HookContext) -> None:
        await queries.delete_memory_messages(db=context.db, bot_id=event.bot_id)
