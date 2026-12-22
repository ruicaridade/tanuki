import asyncio
import logging
from collections.abc import AsyncGenerator, Mapping
from contextlib import AsyncExitStack, asynccontextmanager

import httpx2
from mcp.client.session import ClientSession
from mcp.client.streamable_http import streamable_http_client
from mcp.types import PaginatedRequestParams
from pydantic import JsonValue

from tanuki.errors.tool import GatewayError
from tanuki.plugin.turn import McpServer
from tanuki.schema.mcp import McpDefinition, McpResult
from tanuki.schema.permission import ToolPermission

logger = logging.getLogger(__name__)
MAX_PAGES = 20


@asynccontextmanager
async def session(server: McpServer) -> AsyncGenerator[ClientSession]:
    async with AsyncExitStack() as stack:
        client = server.client
        if client is None:
            headers = dict(server.headers)
            token = await server.issue_token() if server.issue_token is not None else server.token
            if token is not None:
                headers["Authorization"] = f"Bearer {token.get_secret_value()}"
            client = await stack.enter_async_context(
                httpx2.AsyncClient(headers=headers, timeout=30, trust_env=False, transport=server.transport)
            )

        reader, writer = await stack.enter_async_context(
            streamable_http_client(url=server.url, http_client=client)
        )
        connection = await stack.enter_async_context(
            ClientSession(read_stream=reader, write_stream=writer, read_timeout_seconds=30)
        )
        await connection.initialize()
        yield connection


async def discover(server: McpServer, permissions: Mapping[str, ToolPermission]) -> list[McpDefinition]:
    if not any(permission.server == server.prefix for permission in permissions.values()):
        return []

    definitions: list[McpDefinition] = []
    params = None
    try:
        async with asyncio.timeout(10), session(server=server) as connection:
            for _ in range(MAX_PAGES):
                page = await connection.list_tools(params=params)
                for tool in page.tools:
                    name = f"{server.prefix}_{tool.name}"
                    permission = permissions.get(name)
                    if permission is None or permission.server != server.prefix:
                        continue
                    if server.read_prefixes and not tool.name.startswith(server.read_prefixes):
                        continue
                    definitions.append(
                        McpDefinition(
                            name=name,
                            description=permission.description or tool.description or name,
                            input_schema=tool.input_schema,
                        )
                    )
                if page.next_cursor is None:
                    return definitions
                params = PaginatedRequestParams(cursor=page.next_cursor)
    except Exception as error:
        logger.warning("MCP discovery failed for %s (%s)", server.prefix, type(error).__name__)
        return []
    logger.warning("Too many MCP tool pages for %s", server.prefix)
    return []


async def forward(arguments: dict[str, JsonValue], *, server: McpServer, name: str) -> McpResult:
    try:
        async with asyncio.timeout(60), session(server=server) as connection:
            response = await connection.call_tool(
                name=name.removeprefix(f"{server.prefix}_"), arguments=arguments
            )
            return McpResult(
                content=response.content,
                structured_content=response.structured_content,
                is_error=response.is_error,
            )
    except Exception as error:
        logger.warning("MCP invocation failed for %s (%s)", name, type(error).__name__)
        raise GatewayError("Upstream MCP request failed") from None
