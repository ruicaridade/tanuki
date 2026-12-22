from collections.abc import AsyncGenerator, Mapping, Sequence
from contextlib import asynccontextmanager
from dataclasses import dataclass
from pathlib import Path
from typing import TYPE_CHECKING, Any, ClassVar

from fastapi import APIRouter
from sqlalchemy import MetaData
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.engine.hooks import Hooks, Schedule
from tanuki.plugin.turn import PluginTurn
from tanuki.schema.events.base import Event
from tanuki.schema.permission import ToolPermission
from tanuki.schema.skill import SkillScope

if TYPE_CHECKING:
    from tanuki.lib.context import PluginContext
    from tanuki.tools.base import Tool, ToolContext


@dataclass(frozen=True, kw_only=True)
class SkillDirectory:
    path: Path
    scope: SkillScope


@dataclass(frozen=True, kw_only=True)
class PluginTables:
    metadata: MetaData
    migrations: Path


class Plugin(Hooks):
    tables: ClassVar[PluginTables | None] = None
    permissions: ClassVar[tuple[ToolPermission, ...]] = ()
    skill_directories: ClassVar[tuple[SkillDirectory, ...]] = ()
    events: ClassVar[tuple[type[Event], ...]] = ()
    handles: ClassVar[tuple[type[Event], ...]] = ()
    simulation_tools: ClassVar[tuple[type[Tool], ...]] = ()
    bot_tools: ClassVar[Mapping[str, str]] = dict[str, str]()

    @asynccontextmanager
    async def lifespan(self, tanuki: PluginContext) -> AsyncGenerator[Any]:
        yield

    async def load_schedules(self, db: AsyncSession) -> Sequence[Schedule]:
        return ()

    def routers(self) -> list[APIRouter]:
        return []

    @asynccontextmanager
    async def turn(self, db: AsyncSession, context: ToolContext) -> AsyncGenerator[PluginTurn]:
        yield PluginTurn()
