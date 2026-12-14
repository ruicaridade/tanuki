import re
from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from pathlib import Path
from typing import ClassVar, override
from uuid import UUID, uuid4

import httpx2
from fastapi import APIRouter
from pydantic_ai import RunContext
from pydantic_ai.mcp import MCPToolset
from pydantic_ai.tools import ToolDefinition
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.connection import ConnectionChangedError
from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.avatars import avatar_digest
from tanuki.lib.dependencies import ConnectionResolverDep
from tanuki.lib.hooks import HookContext, hook
from tanuki.lib.plugin import ActiveConnection, PluginTurn
from tanuki.lib.prompts import render, template_environment
from tanuki.lib.runtime import TanukiRuntime
from tanuki.lib.workflow import IntegrationAction
from tanuki.models.bot import Bot
from tanuki.plugins.linear import queries
from tanuki.plugins.linear.errors import LinearSharedAppError
from tanuki.plugins.linear.events import (
    LinearCommentCreated,
    LinearCommentRequested,
    LinearIssueCreated,
    LinearIssueUpdated,
)
from tanuki.plugins.linear.router import avatar_path, create_router
from tanuki.plugins.linear.schema import (
    PLUGIN_NAME,
    LinearAuthor,
    LinearBotSettings,
    LinearCommentCreate,
    LinearCredential,
    LinearSettings,
)
from tanuki.plugins.linear.service import LinearGraphqlIssues
from tanuki.plugins.linear.tokens import LinearAccess, LinearApp, LinearBearer, LinearTokens
from tanuki.plugins.linear.tools import LinearTool
from tanuki.queries import connection as connections
from tanuki.queries.bot import get_bot_by_id
from tanuki.schema.connection import BotConnectionVersion
from tanuki.schema.events.base import Event
from tanuki.schema.workflow import WorkflowDelivery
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


class LinearPlugin(IntegrationAction[LinearCredential, LinearSettings, LinearBotSettings]):
    name: ClassVar[str] = PLUGIN_NAME
    delivery_receipt = LinearCommentCreated
    action_label = "Linear comment"
    target_hint = "Paste a Linear issue link or enter its identifier, for example ENG-123."
    description: ClassVar[str] = (
        "Linear issues, projects and comments, through a Linear OAuth app with client credentials "
        "that acts as the bot"
    )
    events: ClassVar[tuple[type[Event], ...]] = (
        LinearIssueCreated,
        LinearIssueUpdated,
        LinearCommentCreated,
        LinearCommentRequested,
    )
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

    async def _writable(self, db: AsyncSession, settings: LinearSettings, connection_id: UUID) -> bool:
        if settings.read_only or await queries.list_connection_names_by_client_id(
            db=db, client_id=settings.client_id, excluding=connection_id
        ):
            return False
        return len(await connections.list_connected_bot_names(db=db, connection_id=connection_id)) == 1

    @override
    async def prepare(
        self,
        *,
        db: AsyncSession,
        binding: BotConnectionVersion,
        settings: LinearSettings,
        bot_settings: LinearBotSettings,
        delivery: WorkflowDelivery,
    ) -> LinearCommentRequested | None:
        link = re.fullmatch(r"https://linear[.]app/[^/]+/issue/([^/?#]+)(?:[/?#].*)?", delivery.target)
        issue = (link.group(1) if link else delivery.target).upper()
        if (
            not re.fullmatch(r"[A-Z0-9_]{1,10}-[1-9][0-9]*", issue)
            or (bot_settings.teams is not None and issue.partition("-")[0] not in bot_settings.teams)
            or not await self._writable(db=db, settings=settings, connection_id=binding.connection_id)
        ):
            return None
        return LinearCommentRequested(
            binding=binding, draft=LinearCommentCreate(issue=issue, body=delivery.text)
        )

    @hook(LinearCommentRequested, name="post_comment", external_write=True)
    async def post_comment(
        self, event: LinearCommentRequested, context: HookContext, resolver: ConnectionResolverDep
    ) -> None:
        connection = await self.delivery_connection(connections=resolver, event=event)
        if not await self._writable(db=context.db, settings=connection.settings, connection_id=connection.id):
            raise ConnectionChangedError()

        bot = await get_bot_by_id(db=context.db, bot_id=event.binding.bot_id)
        client, _ = self._started()
        access = self._access(connection=connection, writable=True)
        service = LinearGraphqlIssues(client=client, access=access, teams=connection.bot_settings.teams)
        comment = await service.comment(
            draft=event.draft, author=self._author(bot=bot), operation_id=context.operation_id
        )
        await context.events.emit(
            event=LinearCommentCreated(
                bot_id=bot.id,
                connection_id=connection.id,
                comment_id=comment.id,
                issue=comment.issue,
                url=comment.url,
            )
        )

    @asynccontextmanager
    @override
    async def integrate(
        self, db: AsyncSession, context: ToolContext, connection: LinearConnection
    ) -> AsyncGenerator[PluginTurn]:
        client, _ = self._started()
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
        access = self._access(connection=connection, writable=writable)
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

    def _access(self, connection: LinearConnection, writable: bool) -> LinearAccess:
        _, tokens = self._started()
        return tokens.access(
            connection_id=connection.id,
            connection=connection.name,
            app=LinearApp(
                client_id=connection.settings.client_id, client_secret=connection.credential.client_secret
            ),
            scopes=WRITE_SCOPES if writable else READ_SCOPES,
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
