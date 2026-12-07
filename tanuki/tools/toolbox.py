from typing import TYPE_CHECKING, override

from pydantic import ValidationError

from tanuki.errors.base import TanukiError
from tanuki.errors.tool import ToolDefinitionError, ToolNotFoundError
from tanuki.lib.builtins import bot_tools
from tanuki.models.bot import Bot
from tanuki.proto.bot import BotToolProtocol
from tanuki.schema.bot import BotChannel, BotTool
from tanuki.schema.harness import HarnessFunction, HarnessToolCall, HarnessToolResult
from tanuki.tools.base import Tool, ToolContext

if TYPE_CHECKING:
    from types_aiobotocore_bedrock_agentcore.type_defs import HarnessToolTypeDef


class Toolbox(BotToolProtocol):
    def __init__(self, tools: list[Tool]) -> None:
        self.tools = {type(tool): tool for tool in tools}

    @override
    async def run_tool(
        self, bot: Bot, session_id: str, channel: BotChannel, call: HarnessToolCall
    ) -> HarnessToolResult:
        context = ToolContext(bot=bot, session_id=session_id, channel=channel)

        try:
            tool = self._find(context=context, name=call.name)
            text = await tool.run(context=context, call=call)
        except (ValidationError, TanukiError) as error:
            return HarnessToolResult(tool_use_id=call.tool_use_id, text=str(error), failed=True)

        return HarnessToolResult(tool_use_id=call.tool_use_id, text=text)

    def _find(self, context: ToolContext, name: str) -> Tool:
        tool_types = bot_tools(bot=context.bot, channel=context.channel)
        tool_type = next((tool_type for tool_type in tool_types if name in tool_type.specs), None)
        tool = None if tool_type is None else self.tools.get(tool_type)

        if tool is None:
            raise ToolNotFoundError(bot=context.bot.name, name=name)

        return tool


def describe_tools(bot: Bot, channel: BotChannel) -> list[HarnessFunction]:
    functions = [
        function for tool_type in bot_tools(bot=bot, channel=channel) for function in tool_type.describe()
    ]
    names = [function.name for function in functions]

    if len(names) != len(set(names)):
        raise ToolDefinitionError(f"bot {bot.name!r} has tools with the same name: {sorted(names)}")

    return functions


def harness_tools(bot: Bot, channel: BotChannel) -> list[HarnessToolTypeDef]:
    tools: list[HarnessToolTypeDef] = [
        {
            "type": "inline_function",
            "name": function.name,
            "config": {
                "inlineFunction": {
                    "description": function.description,
                    "inputSchema": function.input_schema,
                },
            },
        }
        for function in describe_tools(bot=bot, channel=channel)
    ]

    if BotTool.BROWSER.value in bot.tools:
        tools.append({"type": "agentcore_browser", "name": "browser"})

    if BotTool.CODE_INTERPRETER.value in bot.tools:
        tools.append({"type": "agentcore_code_interpreter", "name": "code_interpreter"})

    return tools


def allowed_tools(bot: Bot, tools: list[HarnessToolTypeDef]) -> list[str]:
    return [*(tool.value for tool in bot.config.builtin_tools), *(f"@{tool['name']}" for tool in tools)]
