from typing import ClassVar

from tanuki.proto import BotAccessProtocol, BotRegistryProtocol, ConnectionManageProtocol
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.connection import (
    BotConnectionDetail,
    BotConnectionUpdate,
    ConnectionBuilderAssign,
    ConnectionBuilderBot,
    ConnectionBuilderUnassign,
    ConnectionListItem,
    ConnectionTypeListItem,
)
from tanuki.tools.base import Tool, ToolContext, ToolGrant, tool


class ConnectionTool(Tool):
    external_write = False
    grant: ClassVar[ToolGrant | None] = ToolGrant.BOT_BUILDER

    def __init__(
        self,
        registry: BotRegistryProtocol,
        access: BotAccessProtocol,
        connections: ConnectionManageProtocol,
    ) -> None:
        self.registry = registry
        self.access = access
        self.connections = connections

    @tool(
        "List the services a bot can be connected to, such as GitHub or Sentry, with the settings each "
        "connection and each connected bot takes."
    )
    async def list_connection_types(self) -> list[ConnectionTypeListItem]:
        return self.connections.list_types()

    @tool(
        "List the connections Tanuki admins have set up, by service and name, with the bots using each. "
        "Each connection carries its own access to the service, such as read-only or full."
    )
    async def list_connections(self) -> list[ConnectionListItem]:
        return await self.connections.list_connections()

    @tool("List the services a bot is connected to, with the connection and settings it uses for each.")
    async def list_bot_connections(
        self, context: ToolContext, target: ConnectionBuilderBot
    ) -> list[BotConnectionDetail]:
        bot = await self.registry.get_bot(name=target.bot)
        for user_id in context.participants:
            await self.access.require(bot=bot, user_id=user_id, level=BotAccessLevel.USE)

        return await self.connections.list_bot_connections(bot=bot)

    @tool(
        "Connect a bot to a service through one of the connections from list_connections, replacing any "
        "connection it already has to that service. Only a Tanuki admin can."
    )
    async def connect_bot(
        self, context: ToolContext, request: ConnectionBuilderAssign
    ) -> BotConnectionDetail:
        for user_id in context.participants:
            await self.connections.require_admin(user_id=user_id)
        bot = await self.registry.get_bot(name=request.bot)

        return await self.connections.assign(
            bot=bot,
            plugin=request.plugin,
            request=BotConnectionUpdate(connection=request.connection, settings=request.settings),
            assigned_by=context.initiator_user_id,
        )

    @tool("Disconnect a bot from a service. Only a Tanuki admin can.")
    async def disconnect_bot(
        self, context: ToolContext, request: ConnectionBuilderUnassign
    ) -> list[BotConnectionDetail]:
        for user_id in context.participants:
            await self.connections.require_admin(user_id=user_id)
        bot = await self.registry.get_bot(name=request.bot)

        await self.connections.unassign(
            bot=bot, plugin=request.plugin, unassigned_by=context.initiator_user_id
        )
        return await self.connections.list_bot_connections(bot=bot)
