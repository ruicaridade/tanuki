from collections.abc import Sequence
from dataclasses import dataclass, replace

from tanuki.errors.tool import ToolDefinitionError
from tanuki.lib.builtins import builtin_grants
from tanuki.lib.checkpoints import OPERATION
from tanuki.lib.tracing import tool_span
from tanuki.proto import BotAccessProtocol
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.tool import ToolImage
from tanuki.tools.base import Tool, ToolContext, ToolSpec


@dataclass(frozen=True, kw_only=True)
class BoundTool:
    tool: Tool
    spec: ToolSpec
    context: ToolContext
    access: BotAccessProtocol

    async def run(self, arguments: dict[str, object]) -> str | ToolImage:
        if self.spec.level is not BotAccessLevel.USE:
            for user_id in self.context.participants:
                await self.access.require(bot=self.context.bot, user_id=user_id, level=self.spec.level)

        with tool_span(
            bot_id=str(self.context.bot.id),
            bot_name=self.context.bot.name,
            name=self.spec.name,
            plugin=self.context.origin_plugin,
        ):
            return await self.tool.run(
                context=replace(self.context, operation_id=OPERATION.get()),
                spec=self.spec,
                arguments=arguments,
            )


class ToolRegistry:
    def __init__(self, tools: Sequence[Tool], context: ToolContext, access: BotAccessProtocol) -> None:
        grants = builtin_grants(bot=context.bot)
        bound = [
            BoundTool(tool=tool, spec=spec, context=context, access=access)
            for tool in tools
            if tool.grant is None or tool.grant in grants
            for spec in tool.available(context=context)
        ]
        names = [item.spec.name for item in bound]

        if len(names) != len(set(names)):
            raise ToolDefinitionError(
                f"bot {context.bot.name!r} has tools with the same name: {sorted(names)}"
            )

        self.tools = {item.spec.name: item for item in bound}
