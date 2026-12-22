import re
from collections.abc import AsyncGenerator
from contextlib import AsyncExitStack, asynccontextmanager
from pathlib import Path
from typing import Annotated, ClassVar, override
from uuid import UUID, uuid4

import httpx2
from fastapi import APIRouter, Depends
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.connection import ConnectionChangedError
from tanuki.lib.avatars import avatar_digest
from tanuki.lib.context import PluginContext
from tanuki.lib.dependencies import ConnectionResolverDep
from tanuki.lib.engine.hooks import HookContext, hook
from tanuki.lib.policy.governance import require_delivery
from tanuki.lib.prompts import render, template_environment
from tanuki.lib.state import EventSinkDep
from tanuki.models.bot import Bot
from tanuki.plugin.integration import ActiveConnection, IntegrationAction
from tanuki.plugin.resources import resource
from tanuki.plugin.turn import McpServer, PluginTurn, ResourceRule, ToolRequirements
from tanuki.plugins.integrations.linear import queries
from tanuki.plugins.integrations.linear.errors import LinearSharedAppError
from tanuki.plugins.integrations.linear.events import (
    LinearCommentCreated,
    LinearCommentRequested,
    LinearIssueCreated,
    LinearIssueUpdated,
)
from tanuki.plugins.integrations.linear.router import avatar_path, create_router
from tanuki.plugins.integrations.linear.schema import (
    PLUGIN_NAME,
    LinearAuthor,
    LinearBotSettings,
    LinearCommentCreate,
    LinearCredential,
    LinearSettings,
)
from tanuki.plugins.integrations.linear.service import LinearGraphqlIssues
from tanuki.plugins.integrations.linear.tokens import LinearAccess, LinearApp, LinearBearer, LinearTokens
from tanuki.plugins.integrations.linear.tools import LinearTool
from tanuki.queries import connection as connections
from tanuki.schema.connection import BotConnectionVersion
from tanuki.schema.events.base import Event
from tanuki.schema.permission import ArgumentRule, ToolPermission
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


LinearTokensDep = Annotated[LinearTokens, Depends(resource(kind=LinearTokens))]


async def writable(db: AsyncSession, settings: LinearSettings, connection_id: UUID) -> bool:
    if settings.read_only or await queries.list_connection_names_by_client_id(
        db=db, client_id=settings.client_id, excluding=connection_id
    ):
        return False

    return len(await connections.list_connected_bot_names(db=db, connection_id=connection_id)) == 1


def linear_access(tokens: LinearTokens, connection: LinearConnection, *, write: bool) -> LinearAccess:
    return tokens.access(
        connection_id=connection.id,
        connection=connection.name,
        app=LinearApp(
            client_id=connection.settings.client_id, client_secret=connection.credential.client_secret
        ),
        scopes=WRITE_SCOPES if write else READ_SCOPES,
    )


async def get_linear_target(
    events: EventSinkDep, connections: ConnectionResolverDep
) -> tuple[Bot, LinearConnection]:
    bot, connection = await LinearPlugin.delivery_target(connections=connections, events=events)
    if not await writable(db=events.db, settings=connection.settings, connection_id=connection.id):
        raise ConnectionChangedError()
    return bot, connection


LinearTargetDep = Annotated[tuple[Bot, LinearConnection], Depends(get_linear_target)]


async def get_linear_issues(tokens: LinearTokensDep, target: LinearTargetDep) -> LinearGraphqlIssues:
    _, connection = target
    return LinearGraphqlIssues(
        client=tokens.client, access=linear_access(tokens=tokens, connection=connection, write=True)
    )


LinearIssuesDep = Annotated[LinearGraphqlIssues, Depends(get_linear_issues)]


COMMENT = next(item for item in LinearTool.permissions if item.name == "comment_on_linear_issue")


def issue_requirements(connection: LinearConnection, issues: LinearGraphqlIssues) -> ToolRequirements:
    teams = connection.bot_settings.teams
    return ToolRequirements(
        resource=ResourceRule(
            argument="issue", lookup=issues.issue_team, values=None if teams is None else frozenset(teams)
        )
    )


class LinearPlugin(IntegrationAction[LinearCredential, LinearSettings, LinearBotSettings]):
    permissions = (
        *LinearTool.permissions,
        *(
            ToolPermission(name=f"linear_{tool}", server="linear", external_write=False)
            for tool in (
                "get_issue",
                "list_issues",
                "list_comments",
                "get_project",
                "list_projects",
                "get_team",
                "list_teams",
                "list_cycles",
                "get_document",
                "list_documents",
                "search_documentation",
                "list_issue_statuses",
                "get_issue_status",
                "list_issue_labels",
                "list_project_labels",
                "get_user",
                "list_users",
            )
        ),
    )
    name: ClassVar[str] = PLUGIN_NAME
    delivery_permission = COMMENT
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

    def __init__(self, transport: httpx2.AsyncBaseTransport | None = None) -> None:
        self.transport = transport

    @asynccontextmanager
    @override
    async def lifespan(self, tanuki: PluginContext) -> AsyncGenerator[LinearTokens]:
        async with httpx2.AsyncClient(transport=self.transport, timeout=TIMEOUT) as client:
            yield LinearTokens(client=client)

    @override
    def routers(self) -> list[APIRouter]:
        return [create_router()]

    @override
    async def check_connection(self, credential: LinearCredential, settings: LinearSettings) -> None:
        tokens = self.tanuki.resources.get(kind=LinearTokens)
        await LinearTokens(client=tokens.client).token(
            connection_id=uuid4(),
            connection=self.name,
            app=LinearApp(client_id=settings.client_id, client_secret=credential.client_secret),
            scopes=READ_SCOPES if settings.read_only else WRITE_SCOPES,
        )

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
            or not await writable(db=db, settings=settings, connection_id=binding.connection_id)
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
        arguments = event.draft.model_dump(mode="json")
        await require_delivery(
            db=context.db,
            bot_id=bot.id,
            plugin=self.name,
            permission=self.delivery_permission,
            arguments=arguments,
            binding=event.binding,
            requirements=issue_requirements(connection=connection, issues=issues),
        )
        comment = await issues.comment(
            draft=LinearCommentCreate.model_validate(arguments),
            author=self._author(bot=bot),
            operation_id=context.operation_id,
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
        write = not connection.settings.read_only and not shared_with
        access = linear_access(
            tokens=self.tanuki.resources.get(kind=LinearTokens), connection=connection, write=write
        )
        teams = connection.bot_settings.teams
        async with AsyncExitStack() as stack:
            requirements: dict[str, ToolRequirements] = {}
            tools: list[Tool] = []
            if write:
                issues = await stack.enter_async_context(
                    self.turn_service(
                        provider=get_linear_issues,
                        target=get_linear_target,
                        context=context,
                        connection=connection,
                    )
                )
                binding = issue_requirements(connection=connection, issues=issues)
                requirements = {
                    "create_linear_issue": ToolRequirements(
                        constraints=()
                        if teams is None
                        else (ArgumentRule(argument="team", values=frozenset(teams)),)
                    ),
                    "update_linear_issue": binding,
                    COMMENT.name: binding,
                }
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
                    requirements=requirements,
                    tools=tools,
                    servers=[
                        McpServer(
                            url=MCP_URL, prefix=MCP_PREFIX, client=reader, read_prefixes=READ_TOOL_PREFIXES
                        )
                    ],
                    instructions=render(
                        template=TEMPLATE,
                        writable=write,
                        teams=teams,
                        shared_with=shared_with if not connection.settings.read_only else [],
                    ),
                )

    def _author(self, bot: Bot) -> LinearAuthor:
        public_url = self.tanuki.settings.public_url

        return LinearAuthor(
            name=bot.display_name,
            icon_url=None
            if public_url is None
            else str(public_url).rstrip("/")
            + f"/plugins/{PLUGIN_NAME}"
            + avatar_path(bot_id=bot.id, digest=avatar_digest(avatar=bot.avatar)),
        )
