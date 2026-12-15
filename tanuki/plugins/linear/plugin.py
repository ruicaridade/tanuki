import re
from collections.abc import AsyncGenerator
from contextlib import AsyncExitStack, asynccontextmanager
from pathlib import Path
from typing import Annotated, ClassVar, override
from uuid import UUID, uuid4

import httpx2
from fastapi import APIRouter, Depends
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
from tanuki.lib.state import CurrentRuntime, EventSinkDep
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
from tanuki.plugins.linear.proto import LinearIssuesProtocol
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


async def get_linear_target(
    runtime: CurrentRuntime, events: EventSinkDep, connections: ConnectionResolverDep
) -> tuple[Bot, LinearConnection]:
    plugin = runtime.plugin_registry.plugin(kind=LinearPlugin)
    bot, connection = await plugin.delivery_target(connections=connections, events=events)
    if not await plugin.writable(db=events.db, settings=connection.settings, connection_id=connection.id):
        raise ConnectionChangedError()
    return bot, connection


LinearTargetDep = Annotated[tuple[Bot, LinearConnection], Depends(get_linear_target)]


async def get_linear_issues(runtime: CurrentRuntime, target: LinearTargetDep) -> LinearIssuesProtocol:
    plugin = runtime.plugin_registry.plugin(kind=LinearPlugin)
    _, connection = target
    client, _ = plugin.started()
    return LinearGraphqlIssues(
        client=client,
        access=plugin.access(connection=connection, writable=True),
        teams=connection.bot_settings.teams,
    )


LinearIssuesDep = Annotated[LinearIssuesProtocol, Depends(get_linear_issues)]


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
        client, _ = self.started()
        await LinearTokens(client=client).token(
            connection_id=uuid4(),
            connection=self.name,
            app=LinearApp(client_id=settings.client_id, client_secret=credential.client_secret),
            scopes=READ_SCOPES if settings.read_only else WRITE_SCOPES,
        )

    async def writable(self, db: AsyncSession, settings: LinearSettings, connection_id: UUID) -> bool:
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
            or not await self.writable(db=db, settings=settings, connection_id=binding.connection_id)
        ):
            return None
        return LinearCommentRequested(
            binding=binding, draft=LinearCommentCreate(issue=issue, body=delivery.text)
        )

    @hook(LinearCommentRequested, name="post_comment", external_write=True)
    async def post_comment(
        self,
        event: LinearCommentRequested,
        context: HookContext,
        target: LinearTargetDep,
        issues: LinearIssuesDep,
    ) -> None:
        bot, connection = target
        comment = await issues.comment(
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
        access = self.access(connection=connection, writable=writable)
        teams = connection.bot_settings.teams
        async with AsyncExitStack() as stack:
            tools: list[Tool] = []
            if writable:
                issues = await stack.enter_async_context(
                    self.turn_service(
                        provider=get_linear_issues,
                        target=get_linear_target,
                        context=context,
                        connection=connection,
                    )
                )
                tools.append(
                    LinearTool(
                        issues=issues, author=self._author(bot=context.bot), connection_id=connection.id
                    )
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

    def access(self, connection: LinearConnection, writable: bool) -> LinearAccess:
        _, tokens = self.started()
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

    def started(self) -> tuple[httpx2.AsyncClient, LinearTokens]:
        if self.client is None or self.tokens is None:
            raise PluginRegistrationError(f"plugin {self.name!r} hasn't started")

        return self.client, self.tokens


def _reads_only(context: RunContext[None], definition: ToolDefinition) -> bool:
    return definition.name.startswith(READ_TOOL_PREFIXES)
