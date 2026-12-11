from collections.abc import Awaitable, Callable
from dataclasses import replace

from pydantic import ValidationError
from pydantic_ai import Tool as AgentTool
from pydantic_ai.exceptions import ModelRetry, ToolFailed
from pydantic_ai.messages import BinaryContent
from pydantic_ai.toolsets import FunctionToolset

from tanuki.errors.base import TanukiError
from tanuki.errors.tool import ToolDefinitionError
from tanuki.lib.builtins import builtin_grants
from tanuki.lib.checkpoints import OPERATION
from tanuki.models.bot import Bot
from tanuki.proto import BotAccessProtocol
from tanuki.schema.access import BotAccessLevel
from tanuki.tools.base import Tool, ToolContext, ToolSpec

type ToolRunner = Callable[..., Awaitable[str | BinaryContent]]


class Toolbox:
    def __init__(self, tools: list[Tool], access: BotAccessProtocol) -> None:
        self.tools = tools
        self.access = access

    def local_names(self, context: ToolContext) -> frozenset[str]:
        return frozenset(
            spec.name
            for tool in self._allowed(bot=context.bot)
            for spec in tool.available(context=context)
            if not spec.external_write
        )

    def toolset(self, context: ToolContext) -> FunctionToolset[None]:
        tools = [
            AgentTool[None].from_schema(
                function=_runner(tool=tool, spec=spec, context=context, access=self.access),
                name=spec.name,
                description=spec.description,
                json_schema=spec.input_model.model_json_schema(),
            )
            for tool in self._allowed(bot=context.bot)
            for spec in tool.available(context=context)
        ]
        names = [agent_tool.name for agent_tool in tools]

        if len(names) != len(set(names)):
            raise ToolDefinitionError(
                f"bot {context.bot.name!r} has tools with the same name: {sorted(names)}"
            )

        return FunctionToolset[None](tools=tools)

    def _allowed(self, bot: Bot) -> list[Tool]:
        grants = builtin_grants(bot=bot)
        return [tool for tool in self.tools if tool.grant is None or tool.grant in grants]


def _runner(tool: Tool, spec: ToolSpec, context: ToolContext, access: BotAccessProtocol) -> ToolRunner:
    async def run(**arguments: object) -> str | BinaryContent:
        try:
            if spec.level is not BotAccessLevel.USE:
                for user_id in context.participants:
                    await access.require(bot=context.bot, user_id=user_id, level=spec.level)

            return await tool.run(
                context=replace(context, operation_id=OPERATION.get()), spec=spec, arguments=arguments
            )
        except ValidationError as error:
            raise ModelRetry(str(error)) from error
        except TanukiError as error:
            raise ToolFailed(str(error)) from error

    return run
