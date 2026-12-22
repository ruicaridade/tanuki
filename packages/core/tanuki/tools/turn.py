from collections.abc import AsyncGenerator, Mapping, Sequence
from contextlib import asynccontextmanager
from dataclasses import dataclass

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.plugin.turn import PluginTurn
from tanuki.proto import BotAccessProtocol, TurnPluginsProtocol
from tanuki.queries import control
from tanuki.schema.connection import UnsealedConnection
from tanuki.schema.control import ControlUpdate
from tanuki.tools.base import Tool, ToolContext
from tanuki.tools.toolbox import BoundTool, Toolbox, ToolLimit


@dataclass(frozen=True, kw_only=True)
class OpenedTools:
    turns: Sequence[PluginTurn]
    tools: Mapping[str, BoundTool]


class TurnTools:
    def __init__(
        self,
        *,
        db: AsyncSession,
        tools: Sequence[Tool],
        access: BotAccessProtocol,
        plugins: TurnPluginsProtocol,
    ) -> None:
        self.db = db
        self.tools = tools
        self.access = access
        self.plugins = plugins

    @asynccontextmanager
    async def open(
        self,
        context: ToolContext,
        connected: Mapping[str, UnsealedConnection],
        limit: ToolLimit | None = None,
    ) -> AsyncGenerator[OpenedTools]:
        stored = await control.find_control(db=self.db, bot_id=context.bot.id)
        policy = ControlUpdate.model_validate(stored, from_attributes=True) if stored else ControlUpdate()

        async with self.plugins.open_turn(db=self.db, context=context, connected=connected) as opened:
            toolbox = Toolbox(context=context, access=self.access, policy=policy, limit=limit)
            toolbox.add_core(tools=self.tools)

            for plugin, turn in opened:
                assigned = connected.get(plugin.name)
                await toolbox.add_plugin(
                    plugin=plugin, turn=turn, binding=None if assigned is None else assigned.binding
                )

            yield OpenedTools(turns=[turn for _, turn in opened], tools=toolbox.tools)
