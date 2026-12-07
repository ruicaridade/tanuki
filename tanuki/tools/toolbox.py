from typing import TYPE_CHECKING, override

from pydantic import ValidationError

from tanuki.errors.base import TanukiError
from tanuki.errors.tool import ToolDefinitionError, ToolNotFoundError
from tanuki.lib.builtins import builtin_grants
from tanuki.models.bot import Bot
from tanuki.proto.bot import BotToolProtocol
from tanuki.schema.bot import BotTool
from tanuki.schema.harness import HarnessFunction, HarnessToolCall, HarnessToolResult
from tanuki.tools.base import Tool, ToolContext

if TYPE_CHECKING:
    from types_aiobotocore_bedrock_agentcore.type_defs import HarnessToolTypeDef


class Toolbox(BotToolProtocol):
    def __init__(self, tools: list[Tool]) -> None:
        self.tools = tools

    @override
    def describe(self, context: ToolContext) -> list[HarnessFunction]:
        functions = [
            spec.to_function()
            for tool in self._allowed(bot=context.bot)
            for spec in tool.available(context=context)
        ]
        names = [function.name for function in functions]

        if len(names) != len(set(names)):
            raise ToolDefinitionError(
                f"bot {context.bot.name!r} has tools with the same name: {sorted(names)}"
            )

        return functions

    @override
    async def run_tool(self, context: ToolContext, call: HarnessToolCall) -> HarnessToolResult:
        try:
            tool = self._find(context=context, name=call.name)
            text = await tool.run(context=context, call=call)
        except (ValidationError, TanukiError) as error:
            return HarnessToolResult(tool_use_id=call.tool_use_id, text=str(error), failed=True)

        return HarnessToolResult(tool_use_id=call.tool_use_id, text=text)

    def _allowed(self, bot: Bot) -> list[Tool]:
        grants = builtin_grants(bot=bot)
        return [tool for tool in self.tools if tool.grant is None or tool.grant in grants]

    def _find(self, context: ToolContext, name: str) -> Tool:
        tool = next(
            (
                tool
                for tool in self._allowed(bot=context.bot)
                if any(spec.name == name for spec in tool.available(context=context))
            ),
            None,
        )

        if tool is None:
            raise ToolNotFoundError(bot=context.bot.name, name=name)

        return tool


def harness_tools(bot: Bot, functions: list[HarnessFunction]) -> list[HarnessToolTypeDef]:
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
        for function in functions
    ]

    if BotTool.BROWSER.value in bot.tools:
        tools.append({"type": "agentcore_browser", "name": "browser"})

    if BotTool.CODE_INTERPRETER.value in bot.tools:
        tools.append({"type": "agentcore_code_interpreter", "name": "code_interpreter"})

    return tools


def allowed_tools(bot: Bot, tools: list[HarnessToolTypeDef]) -> list[str]:
    return [*(tool.value for tool in bot.config.builtin_tools), *(f"@{tool['name']}" for tool in tools)]
