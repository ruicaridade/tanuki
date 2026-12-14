from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from pathlib import Path
from typing import ClassVar, override
from uuid import uuid4

import httpx2
from fastapi import APIRouter
from pydantic_ai import RunContext
from pydantic_ai.mcp import MCPToolset
from pydantic_ai.tools import ToolDefinition
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.avatars import avatar_digest
from tanuki.lib.plugin import ActiveConnection, IntegrationPlugin, PluginTurn
from tanuki.lib.prompts import render, template_environment
from tanuki.lib.runtime import TanukiRuntime
from tanuki.models.bot import Bot
from tanuki.plugins.linear import queries
from tanuki.plugins.linear.errors import LinearSharedAppError
from tanuki.plugins.linear.events import LinearCommentCreated, LinearIssueCreated, LinearIssueUpdated
from tanuki.plugins.linear.router import avatar_path, create_router
from tanuki.plugins.linear.schema import (
    PLUGIN_NAME,
    LinearAuthor,
    LinearBotSettings,
    LinearCredential,
    LinearSettings,
)
from tanuki.plugins.linear.service import LinearGraphqlIssues
from tanuki.plugins.linear.tokens import LinearApp, LinearBearer, LinearTokens
from tanuki.plugins.linear.tools import LinearTool
from tanuki.queries import connection as connections
from tanuki.schema.events.base import Event
from tanuki.tools.base import Tool, ToolContext

MCP_URL = "https://mcp.linear.app/mcp/readonly"
MCP_PREFIX = "linear"
READ_TOOL_PREFIXES = ("get_", "list_", "search_", "extract_")
READ_SCOPES = "read"
WRITE_SCOPES = "read,write"
TIMEOUT = 30
PROMPTS = template_environment(directory=Path(__file__).resolve().parent / "prompts")
TEMPLATE = PROMPTS.get_template("linear.md.j2")
UNAVAILABLE_TEMPLATE = PROMPTS.get_template("unavailable.md.j2")

type LinearConnection = ActiveConnection[LinearCredential, LinearSettings, LinearBotSettings]


class LinearPlugin(IntegrationPlugin[LinearCredential, LinearSettings, LinearBotSettings]):
    name: ClassVar[str] = PLUGIN_NAME
    description: ClassVar[str] = (
        "Linear issues, projects and comments, through a Linear OAuth app with client credentials "
        "that acts as the bot"
    )
    events: ClassVar[tuple[type[Event], ...]] = (LinearIssueCreated, LinearIssueUpdated, LinearCommentCreated)
    credential_model = LinearCredential
    settings_model = LinearSettings
    bot_settings_model = LinearBotSettings
    client: httpx2.AsyncClient | None = None
    tokens: LinearTokens | None = None

    def __init__(self, transport: httpx2.AsyncBaseTransport | None = None) -> None:
        self.transport = transport

    @asynccontextmanager
    @override
    async def lifespan(self, runtime: TanukiRuntime) -> AsyncGenerator[None]:
        async with httpx2.AsyncClient(transport=self.transport, timeout=TIMEOUT) as client:
            self.client = client
            self.tokens = LinearTokens(client=client)

            try:
                yield
            finally:
                self.client = None
                self.tokens = None

    @override
    def routers(self) -> list[APIRouter]:
        return [create_router()]

    @override
    async def check_connection(self, credential: LinearCredential, settings: LinearSettings) -> None:
        client, _ = self._started()
        await LinearTokens(client=client).token(
            connection_id=uuid4(),
            connection=self.name,
            app=LinearApp(client_id=settings.client_id, client_secret=credential.client_secret),
            scopes=READ_SCOPES if settings.read_only else WRITE_SCOPES,
        )

    @asynccontextmanager
    @override
    async def integrate(
        self, db: AsyncSession, context: ToolContext, connection: LinearConnection
    ) -> AsyncGenerator[PluginTurn]:
        client, tokens = self._started()
        sharing = await queries.list_connection_names_by_client_id(
            db=db, client_id=connection.settings.client_id, excluding=connection.id
        )

        if sharing:
            yield PluginTurn(
                instructions=render(
                    template=UNAVAILABLE_TEMPLATE, reason=str(LinearSharedAppError(connection=sharing[0]))
                )
            )
            return

        shared_with = [
            name
            for name in await connections.list_connected_bot_names(db=db, connection_id=connection.id)
            if name != context.bot.name
        ]
        writable = not connection.settings.read_only and not shared_with
        access = tokens.access(
            connection_id=connection.id,
            connection=connection.name,
            app=LinearApp(
                client_id=connection.settings.client_id, client_secret=connection.credential.client_secret
            ),
            scopes=WRITE_SCOPES if writable else READ_SCOPES,
        )
        teams = connection.bot_settings.teams
        tools: list[Tool] = (
            [
                LinearTool(
                    issues=LinearGraphqlIssues(client=client, access=access, teams=teams),
                    author=self._author(bot=context.bot),
                    connection_id=connection.id,
                )
            ]
            if writable
            else []
        )

        async with httpx2.AsyncClient(
            transport=self.transport,
            timeout=TIMEOUT,
            auth=LinearBearer(access=access),
        ) as reader:
            yield PluginTurn(
                tools=tools,
                toolsets=[
                    MCPToolset[None](MCP_URL, id=MCP_PREFIX, http_client=reader)
                    .filtered(_reads_only)
                    .prefixed(MCP_PREFIX)
                ],
                instructions=render(
                    template=TEMPLATE,
                    writable=writable,
                    teams=teams,
                    shared_with=shared_with if not connection.settings.read_only else [],
                ),
            )

    def _author(self, bot: Bot) -> LinearAuthor:
        public_url = self.runtime.settings.public_url

        return LinearAuthor(
            name=bot.display_name,
            icon_url=None
            if public_url is None
            else str(public_url).rstrip("/")
            + f"/plugins/{PLUGIN_NAME}"
            + avatar_path(bot_id=bot.id, digest=avatar_digest(avatar=bot.avatar)),
        )

    def _started(self) -> tuple[httpx2.AsyncClient, LinearTokens]:
        if self.client is None or self.tokens is None:
            raise PluginRegistrationError(f"plugin {self.name!r} hasn't started")

        return self.client, self.tokens


def _reads_only(context: RunContext[None], definition: ToolDefinition) -> bool:
    return definition.name.startswith(READ_TOOL_PREFIXES)
