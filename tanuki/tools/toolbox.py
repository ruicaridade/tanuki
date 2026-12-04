from typing import override

from pydantic import ValidationError

from tanuki.errors.base import TanukiError
from tanuki.errors.tool import ToolDefinitionError, ToolNotFoundError
from tanuki.lib.builtins import bot_tools
from tanuki.models.bot import Bot
from tanuki.proto.bot import BotToolProtocol
from tanuki.schema.harness import HarnessFunction, HarnessToolCall, HarnessToolResult
from tanuki.tools.base import Tool, ToolContext


class Toolbox(BotToolProtocol):
    def __init__(self, tools: list[Tool]) -> None:
        self.tools = {type(tool): tool for tool in tools}

    @override
    async def run_tool(self, bot: Bot, session_id: str, call: HarnessToolCall) -> HarnessToolResult:
        context = ToolContext(bot=bot, session_id=session_id)

        try:
            tool = self._find(bot=bot, name=call.name)
            text = await tool.run(context=context, call=call)
        except (ValidationError, TanukiError) as error:
            return HarnessToolResult(tool_use_id=call.tool_use_id, text=str(error), failed=True)

        return HarnessToolResult(tool_use_id=call.tool_use_id, text=text)

    def _find(self, bot: Bot, name: str) -> Tool:
        tool_type = next((tool_type for tool_type in bot_tools(bot=bot) if name in tool_type.specs), None)
        tool = None if tool_type is None else self.tools.get(tool_type)

        if tool is None:
            raise ToolNotFoundError(bot=bot.name, name=name)

        return tool


def describe_tools(bot: Bot) -> list[HarnessFunction]:
    functions = [function for tool_type in bot_tools(bot=bot) for function in tool_type.describe()]
    names = [function.name for function in functions]

    if len(names) != len(set(names)):
        raise ToolDefinitionError(f"bot {bot.name!r} has tools with the same name: {sorted(names)}")

    return functions
