from collections.abc import Awaitable, Callable, Mapping, Sequence
from dataclasses import dataclass, replace
from functools import partial

from pydantic import JsonValue

from tanuki.errors.tool import ToolDefinitionError
from tanuki.lib.builtins import builtin_grants
from tanuki.lib.checkpoints import OPERATION
from tanuki.lib.gateway import discover, forward
from tanuki.lib.plugin import McpServer, Plugin, PluginTurn, ToolBinding
from tanuki.lib.tracing import tool_span
from tanuki.proto import BotAccessProtocol
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.connection import BotConnectionVersion, UnsealedConnection
from tanuki.schema.control import ControlUpdate
from tanuki.schema.mcp import McpDefinition, McpResult
from tanuki.schema.permission import Decision, ToolPermission
from tanuki.schema.tool import ToolImage
from tanuki.tools.base import Tool, ToolContext, ToolSpec

type ToolResult = str | ToolImage | McpResult


@dataclass(frozen=True, kw_only=True)
class BoundTool:
    plugin: str | None
    requirements: ToolBinding
    binding: BotConnectionVersion | None
    definition: McpDefinition
    permission: ToolPermission
    context: ToolContext
    access: BotAccessProtocol
    invoke: Callable[[dict[str, JsonValue]], Awaitable[ToolResult]]

    async def run(self, arguments: dict[str, JsonValue]) -> ToolResult:
        with tool_span(
            bot_id=str(self.context.bot.id),
            bot_name=self.context.bot.name,
            name=self.permission.name,
            plugin=self.context.origin_plugin,
        ):
            return await self.invoke(arguments)


async def _local(
    arguments: dict[str, JsonValue], *, tool: Tool, context: ToolContext, spec: ToolSpec
) -> str | ToolImage:
    return await tool.run(
        context=replace(context, operation_id=OPERATION.get()), spec=spec, arguments=dict(arguments)
    )


class ToolRegistry:
    def __init__(self, context: ToolContext, access: BotAccessProtocol) -> None:
        self.tools: dict[str, BoundTool] = {}
        self.context = context
        self.access = access
        self.grants = builtin_grants(bot=context.bot)

    def add(
        self,
        *,
        plugin: str | None,
        definition: McpDefinition,
        permission: ToolPermission,
        invoke: Callable[[dict[str, JsonValue]], Awaitable[ToolResult]],
    ) -> None:
        if definition.name in self.tools:
            raise ToolDefinitionError(f"bot {self.context.bot.name!r} has duplicate tool {definition.name!r}")

        requirements = self.requirements.get(definition.name, ToolBinding())
        if requirements.input_model is not None:
            definition = definition.model_copy(
                update={"input_schema": requirements.input_model.model_json_schema()}
            )
        self.tools[definition.name] = BoundTool(
            requirements=requirements,
            plugin=plugin,
            binding=self.bindings.get(plugin) if plugin is not None else None,
            definition=definition,
            permission=permission,
            context=self.context,
            access=self.access,
            invoke=invoke,
        )

    async def bind(
        self,
        *,
        tools: Sequence[Tool],
        plugins: Sequence[Plugin],
        turns: Sequence[PluginTurn],
        policy: ControlUpdate,
        connected: Mapping[str, UnsealedConnection],
        grant: frozenset[str] | None = None,
        level: BotAccessLevel | None = None,
    ) -> dict[str, BoundTool]:
        self.requirements: Mapping[str, ToolBinding] = {}
        self.bindings = {name: item.binding for name, item in connected.items()}

        def allowed(permission: ToolPermission, plugin: str | None) -> bool:
            decision = policy.decision(
                plugin=plugin,
                tool=permission.name,
                binding=self.bindings.get(plugin) if plugin is not None else None,
            )
            return decision != Decision.DENY and (
                grant is None
                or (
                    permission.name in grant
                    and decision == Decision.ALLOW
                    and level is not None
                    and permission.level.rank <= level.rank
                )
            )

        for tool in tools:
            self.local(
                plugin=None,
                tool=tool,
                permissions={
                    item.name: item for item in tool.permissions if allowed(permission=item, plugin=None)
                },
            )

        for plugin, turn in zip(plugins, turns, strict=True):
            permissions = {
                item.name: item for item in plugin.permissions if allowed(permission=item, plugin=plugin.name)
            }
            self.requirements = turn.bindings
            for tool in turn.tools:
                self.local(plugin=plugin.name, tool=tool, permissions=permissions)
            for server in turn.servers:
                await self.remote(plugin=plugin.name, server=server, permissions=permissions)
        return self.tools

    def local(self, plugin: str | None, tool: Tool, permissions: dict[str, ToolPermission]) -> None:
        if tool.grant is not None and tool.grant not in self.grants:
            return
        for spec in tool.available(context=self.context):
            permission = permissions.get(spec.name)
            if permission is None or permission.server is not None:
                continue
            if permission.level.rank < spec.level.rank or (
                spec.external_write and not permission.external_write
            ):
                raise ToolDefinitionError(f"Permission weakens tool declaration for {spec.name}")
            self.add(
                plugin=plugin,
                definition=McpDefinition(
                    name=spec.name,
                    description=spec.description,
                    input_schema=spec.input_model.model_json_schema(),
                ),
                permission=permission,
                invoke=partial(_local, tool=tool, context=self.context, spec=spec),
            )

    async def remote(self, plugin: str, server: McpServer, permissions: dict[str, ToolPermission]) -> None:
        if server.tools is not None:
            permissions = {name: item for name, item in permissions.items() if name in server.tools}
        for definition in await discover(server=server, permissions=permissions):
            permission = permissions[definition.name]
            self.add(
                plugin=plugin,
                definition=definition,
                permission=permission.model_copy(
                    update={"constraints": (*permission.constraints, *server.constraints)}
                ),
                invoke=partial(forward, server=server, name=definition.name),
            )
