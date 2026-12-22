from collections.abc import Awaitable, Callable, Mapping, Sequence
from dataclasses import dataclass, field, replace
from functools import partial

from pydantic import JsonValue

from tanuki.errors.tool import ToolDefinitionError
from tanuki.lib.builtins import builtin_grants
from tanuki.lib.engine.checkpoints import OPERATION
from tanuki.lib.mcp.gateway import discover, forward
from tanuki.lib.tracing import tool_span
from tanuki.plugin.base import Plugin
from tanuki.plugin.turn import McpServer, PluginTurn, ToolRequirements
from tanuki.proto import BotAccessProtocol
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.connection import BotConnectionVersion
from tanuki.schema.control import ControlUpdate
from tanuki.schema.mcp import McpDefinition, McpResult
from tanuki.schema.permission import Decision, ToolPermission
from tanuki.schema.tool import ToolImage
from tanuki.tools.base import Tool, ToolContext, ToolSpec

type ToolResult = str | ToolImage | McpResult


@dataclass(frozen=True, kw_only=True)
class BoundTool:
    plugin: str | None
    requirements: ToolRequirements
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
        context=replace(context, operation_id=OPERATION.get()), spec=spec, arguments=arguments
    )


@dataclass(frozen=True, kw_only=True)
class ToolLimit:
    tools: frozenset[str]
    level: BotAccessLevel

    def allows(self, permission: ToolPermission) -> bool:
        return permission.name in self.tools and permission.level.rank <= self.level.rank


@dataclass(frozen=True, kw_only=True)
class ToolOffer:
    plugin: str | None = None
    binding: BotConnectionVersion | None = None
    requirements: Mapping[str, ToolRequirements] = field(default_factory=dict)
    permissions: Mapping[str, ToolPermission]


class Toolbox:
    def __init__(
        self,
        *,
        context: ToolContext,
        access: BotAccessProtocol,
        policy: ControlUpdate,
        limit: ToolLimit | None,
    ) -> None:
        self.context = context
        self.access = access
        self.policy = policy
        self.limit = limit
        self.grants = builtin_grants(bot=context.bot)
        self.tools: dict[str, BoundTool] = {}

    def add_core(self, tools: Sequence[Tool]) -> None:
        for tool in tools:
            self._add_local(
                tool=tool,
                offer=ToolOffer(
                    permissions=self._permitted(permissions=tool.permissions, plugin=None, binding=None)
                ),
            )

    async def add_plugin(
        self, plugin: Plugin, turn: PluginTurn, binding: BotConnectionVersion | None
    ) -> None:
        offer = ToolOffer(
            plugin=plugin.name,
            binding=binding,
            requirements=turn.requirements,
            permissions=self._permitted(permissions=plugin.permissions, plugin=plugin.name, binding=binding),
        )
        for tool in turn.tools:
            self._add_local(tool=tool, offer=offer)

        for server in turn.servers:
            await self._add_remote(server=server, offer=offer)

    def _permitted(
        self, permissions: Sequence[ToolPermission], plugin: str | None, binding: BotConnectionVersion | None
    ) -> dict[str, ToolPermission]:
        permitted: dict[str, ToolPermission] = {}

        for permission in permissions:
            decision = self.policy.decision(plugin=plugin, tool=permission.name, binding=binding)

            if decision == Decision.DENY:
                continue

            if self.limit is not None and not (
                decision == Decision.ALLOW and self.limit.allows(permission=permission)
            ):
                continue

            permitted[permission.name] = permission

        return permitted

    def _add_local(self, tool: Tool, offer: ToolOffer) -> None:
        if tool.grant is not None and tool.grant not in self.grants:
            return

        for spec in tool.available(context=self.context):
            permission = offer.permissions.get(spec.name)

            if permission is None or permission.server is not None:
                continue

            if permission.level.rank < spec.level.rank or (
                spec.external_write and not permission.external_write
            ):
                raise ToolDefinitionError(f"Permission weakens tool declaration for {spec.name}")

            self._add(
                offer=offer,
                definition=McpDefinition(
                    name=spec.name,
                    description=spec.description,
                    input_schema=spec.input_model.model_json_schema(),
                ),
                permission=permission,
                invoke=partial(_local, tool=tool, context=self.context, spec=spec),
            )

    async def _add_remote(self, server: McpServer, offer: ToolOffer) -> None:
        permissions = {
            name: item
            for name, item in offer.permissions.items()
            if server.tools is None or name in server.tools
        }

        for definition in await discover(server=server, permissions=permissions):
            permission = permissions[definition.name]
            self._add(
                offer=offer,
                definition=definition,
                permission=permission.model_copy(
                    update={"constraints": (*permission.constraints, *server.constraints)}
                ),
                invoke=partial(forward, server=server, name=definition.name),
            )

    def _add(
        self,
        *,
        offer: ToolOffer,
        definition: McpDefinition,
        permission: ToolPermission,
        invoke: Callable[[dict[str, JsonValue]], Awaitable[ToolResult]],
    ) -> None:
        if definition.name in self.tools:
            raise ToolDefinitionError(f"bot {self.context.bot.name!r} has duplicate tool {definition.name!r}")

        requirements = offer.requirements.get(definition.name, ToolRequirements())

        if requirements.input_model is not None:
            definition = definition.model_copy(
                update={"input_schema": requirements.input_model.model_json_schema()}
            )

        self.tools[definition.name] = BoundTool(
            plugin=offer.plugin,
            binding=offer.binding,
            requirements=requirements,
            definition=definition,
            permission=permission,
            context=self.context,
            access=self.access,
            invoke=invoke,
        )
