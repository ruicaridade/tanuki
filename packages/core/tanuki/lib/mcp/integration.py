from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from typing import override

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.plugin.integration import ActiveConnection, IntegrationPlugin
from tanuki.plugin.turn import McpServer, PluginTurn
from tanuki.schema.base import Schema
from tanuki.schema.mcp import McpCredential, McpDeployment
from tanuki.schema.permission import ToolPermission
from tanuki.tools.base import ToolContext


def mcp_integration(deployment: McpDeployment) -> IntegrationPlugin[McpCredential, Schema, Schema]:
    class DeclaredIntegration(IntegrationPlugin[McpCredential, Schema, Schema]):
        name = deployment.name
        description = f"MCP tools served by {deployment.url}"
        credential_model = McpCredential
        settings_model = Schema
        bot_settings_model = Schema
        permissions = tuple(
            ToolPermission(
                name=f"{deployment.name}_{item.name}",
                description=item.description,
                level=item.level,
                server=deployment.name,
                default=item.default,
                constraints=item.constraints,
                enforced=item.enforced,
                arguments=item.arguments,
            )
            for item in deployment.tools
        )

        @asynccontextmanager
        @override
        async def integrate(
            self,
            db: AsyncSession,
            context: ToolContext,
            connection: ActiveConnection[McpCredential, Schema, Schema],
        ) -> AsyncGenerator[PluginTurn]:
            if connection.credential.audience != deployment.url:
                yield PluginTurn()
                return

            yield PluginTurn(
                servers=[
                    McpServer(url=str(deployment.url), prefix=self.name, token=connection.credential.token)
                ]
            )

    return DeclaredIntegration()
