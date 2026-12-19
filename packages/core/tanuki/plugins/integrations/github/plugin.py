import logging
import re
from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from datetime import timedelta
from pathlib import Path
from typing import Annotated, ClassVar, override

import httpx2
from fastapi import APIRouter, Depends
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.errors.tool import GatewayError
from tanuki.lib.dependencies import BotRegistryDep, ConnectionDep, ConnectionResolverDep
from tanuki.lib.gateway import forward
from tanuki.lib.governance import require_delivery
from tanuki.lib.hooks import HookContext, hook
from tanuki.lib.plugin import McpServer, PluginTurn, ResourceRule, ToolBinding
from tanuki.lib.prompts import render, template_environment
from tanuki.lib.runtime import TanukiRuntime
from tanuki.lib.secrets import SecretSeal
from tanuki.lib.state import CurrentRuntime, EventSinkDep
from tanuki.lib.workflow import IntegrationAction
from tanuki.models.bot import Bot
from tanuki.plugins.integrations.github.api import (
    HTTP_LOGGER,
    GithubApi,
    GithubConnection,
    ManifestCodeFilter,
)
from tanuki.plugins.integrations.github.events import (
    GithubCommentCreated,
    GithubCommentRequested,
    GithubCommitCreated,
    GithubPullRequestOpened,
    GithubReviewSubmitted,
)
from tanuki.plugins.integrations.github.proto import GithubSetupProtocol, GithubWriteProtocol
from tanuki.plugins.integrations.github.receipts import GithubReceipts
from tanuki.plugins.integrations.github.router import create_router
from tanuki.plugins.integrations.github.schema import (
    PLUGIN_NAME,
    GithubBotSettings,
    GithubBranchCreate,
    GithubCommentInput,
    GithubCommentPost,
    GithubCommitChanges,
    GithubConnectionSettings,
    GithubCredential,
    GithubPullRequestOpen,
    GithubPullRequestReview,
)
from tanuki.plugins.integrations.github.service import GithubService, GithubSetupService
from tanuki.plugins.integrations.github.settings import GithubSettings
from tanuki.plugins.integrations.github.tools import GithubTool
from tanuki.schema.connection import BotConnectionVersion
from tanuki.schema.events.base import Event
from tanuki.schema.permission import ArgumentRule, ToolPermission
from tanuki.schema.workflow import WorkflowDelivery
from tanuki.tools.base import ToolContext

PROMPTS = template_environment(directory=Path(__file__).resolve().parent / "prompts")
TEMPLATE = PROMPTS.get_template("github.md.j2")
UNAVAILABLE_TEMPLATE = PROMPTS.get_template("unavailable.md.j2")
TOKEN_SLACK = timedelta(minutes=2)


async def get_github_target(
    runtime: CurrentRuntime, events: EventSinkDep, connections: ConnectionResolverDep
) -> tuple[Bot, GithubConnection]:
    plugin = runtime.plugin_registry.plugin(kind=GithubPlugin)
    return await plugin.delivery_target(connections=connections, events=events)


GithubTargetDep = Annotated[tuple[Bot, GithubConnection], Depends(get_github_target)]


async def get_github(runtime: CurrentRuntime, events: EventSinkDep, target: GithubTargetDep) -> GithubService:
    plugin = runtime.plugin_registry.plugin(kind=GithubPlugin)
    bot, connection = target
    return GithubService(api=plugin.api, connection=connection, bot=bot, events=events)


GithubWriteDep = Annotated[GithubWriteProtocol, Depends(get_github)]


COMMENT = ToolPermission(
    name="github_add_issue_comment", server="github", description="Comment on an issue or pull request."
)
WRITES = (
    COMMENT,
    ToolPermission(
        name="github_create_branch", server="github", description="Create a branch under the bot prefix."
    ),
    ToolPermission(
        name="github_create_pull_request",
        server="github",
        description="Open a pull request from a bot branch.",
    ),
    ToolPermission(
        name="github_pull_request_review_write",
        server="github",
        description="Submit a review for a specific commit.",
        constraints=(ArgumentRule(argument="method", values=frozenset({"create"})),),
    ),
)


def repositories(connection: GithubConnection) -> tuple[ArgumentRule, ...]:
    allowed = connection.bot_settings.repositories
    owner = ArgumentRule(argument="owner", values=frozenset({connection.settings.owner}))
    return (owner,) if allowed is None else (owner, ArgumentRule(argument="repo", values=frozenset(allowed)))


class GithubPlugin(IntegrationAction[GithubCredential, GithubConnectionSettings, GithubBotSettings]):
    permissions = (
        *GithubTool.permissions,
        *WRITES,
        *(
            ToolPermission(name=f"github_{tool}", server="github", external_write=False)
            for tool in (
                "get_file_contents",
                "get_commit",
                "list_commits",
                "list_branches",
                "list_tags",
                "list_releases",
                "get_release_by_tag",
                "get_latest_release",
                "get_tag",
                "issue_read",
                "list_issues",
                "pull_request_read",
                "list_pull_requests",
                "actions_get",
                "actions_list",
                "get_job_logs",
            )
        ),
    )
    name: ClassVar[str] = PLUGIN_NAME
    delivery_permission = COMMENT
    delivery_receipt = GithubCommentCreated
    action_label = "GitHub comment"
    target_hint = "Paste an issue or pull request link, or enter owner/repository#123."
    description: ClassVar[str] = (
        "GitHub, as the bot's own GitHub App: read code, issues and pull requests, create branches, "
        "commit to the bot's branches, open pull requests, review and comment"
    )
    events: ClassVar[tuple[type[Event], ...]] = (
        GithubCommitCreated,
        GithubPullRequestOpened,
        GithubReviewSubmitted,
        GithubCommentCreated,
        GithubCommentRequested,
    )
    credential_model = GithubCredential
    settings_model = GithubConnectionSettings
    bot_settings_model = GithubBotSettings
    _api: GithubApi | None = None

    def __init__(
        self, settings: GithubSettings | None = None, transport: httpx2.AsyncBaseTransport | None = None
    ) -> None:
        self.settings = settings or GithubSettings()
        self.transport = transport

    @asynccontextmanager
    @override
    async def lifespan(self, runtime: TanukiRuntime) -> AsyncGenerator[None]:
        settings = self.settings
        requests = logging.getLogger(HTTP_LOGGER)
        redaction = ManifestCodeFilter()

        requests.addFilter(redaction)

        async with httpx2.AsyncClient(timeout=settings.timeout, transport=self.transport) as client:
            self._api = GithubApi(
                client=client,
                api_url=settings.api_url,
                graphql_url=settings.graphql_url,
                margin=timedelta(seconds=runtime.settings.turn_timeout) + TOKEN_SLACK,
            )

            try:
                yield
            finally:
                self._api = None
                requests.removeFilter(redaction)

    @override
    def routers(self) -> list[APIRouter]:
        return [create_router(setup=self.setup, owner=lambda: self.settings.owner)]

    @override
    async def check_connection(
        self, credential: GithubCredential, settings: GithubConnectionSettings
    ) -> None:
        await self.api.find_installation(credential=credential, owner=settings.owner)

    @override
    async def prepare(
        self,
        *,
        db: AsyncSession,
        binding: BotConnectionVersion,
        settings: GithubConnectionSettings,
        bot_settings: GithubBotSettings,
        delivery: WorkflowDelivery,
    ) -> GithubCommentRequested | None:
        if settings.bot_id != binding.bot_id:
            return None

        web = re.escape(self.settings.web_url.rstrip("/"))
        match = re.fullmatch(r"([^/]+)/([^/#]+)#([1-9][0-9]*)", delivery.target) or re.fullmatch(
            rf"{web}/([^/]+)/([^/]+)/(?:issues|pull)/([1-9][0-9]*)/?(?:[?#].*)?", delivery.target
        )
        if not match:
            return None
        owner, repository, number = match.groups()
        if (
            owner.lower() != settings.owner.lower()
            or repository in {".", ".."}
            or (bot_settings.repositories is not None and repository not in bot_settings.repositories)
        ):
            return None

        return GithubCommentRequested(
            binding=binding,
            draft=GithubCommentPost(repository=repository, number=int(number), body=delivery.text),
        )

    def writer(self, service: GithubWriteProtocol) -> McpServer:
        if self.settings.mcp_url is None:
            raise GatewayError("GitHub MCP is disabled")
        return McpServer(
            url=self.settings.mcp_url,
            transport=self.transport,
            prefix=PLUGIN_NAME,
            issue_token=service.write_token,
            tools=frozenset(item.name for item in WRITES),
            headers={"X-MCP-Tools": ",".join(item.name.removeprefix("github_") for item in WRITES)},
        )

    @hook(GithubCommentRequested, name="post_comment", external_write=True)
    async def post_comment(
        self,
        event: GithubCommentRequested,
        context: HookContext,
        github: GithubWriteDep,
        target: GithubTargetDep,
    ) -> None:
        bot, connection = target
        arguments = GithubCommentInput(
            owner=connection.settings.owner,
            repo=event.draft.repository,
            issue_number=event.draft.number,
            body=event.draft.body,
        ).model_dump(mode="json")
        await require_delivery(
            db=context.db,
            bot_id=bot.id,
            plugin=self.name,
            permission=self.delivery_permission,
            binding=event.binding,
            arguments=arguments,
            requirements=ToolBinding(constraints=repositories(connection=connection)),
        )
        result = await forward(server=self.writer(service=github), name=COMMENT.name, arguments=arguments)
        if result.is_error:
            raise GatewayError("GitHub comment failed")
        receipts = GithubReceipts(
            bot_id=bot.id, connection_id=connection.id, web_url=self.settings.web_url.rstrip("/")
        )
        await context.events.emit(event=receipts.comment(arguments=arguments, result=result))

    @asynccontextmanager
    @override
    async def integrate(
        self, db: AsyncSession, context: ToolContext, connection: GithubConnection
    ) -> AsyncGenerator[PluginTurn]:
        if connection.settings.bot_id != context.bot.id:
            yield PluginTurn(
                instructions=render(
                    template=UNAVAILABLE_TEMPLATE, reason="This GitHub App belongs to a different bot."
                )
            )
            return

        async with self.turn_service(
            provider=get_github, target=get_github_target, context=context, connection=connection
        ) as service:
            settings = connection.bot_settings
            scope = repositories(connection=connection)
            prefix = settings.branch_prefix or f"{context.bot.name}/"
            branch = ArgumentRule(argument="branch", prefix=prefix)
            receipts = GithubReceipts(
                bot_id=context.bot.id, connection_id=connection.id, web_url=self.settings.web_url.rstrip("/")
            )
            events = {"COMMENT", "REQUEST_CHANGES"}
            if settings.approvals:
                events.add("APPROVE")
            servers: list[McpServer] = []
            if self.settings.mcp_url is not None:
                servers.extend(
                    [
                        McpServer(
                            url=self.settings.mcp_url,
                            transport=self.transport,
                            prefix=PLUGIN_NAME,
                            issue_token=service.read_token,
                            constraints=scope,
                            tools=frozenset(
                                item.name for item in self.permissions if not item.external_write
                            ),
                            headers={"X-MCP-Readonly": "true", "X-MCP-Toolsets": self.settings.mcp_toolsets},
                        ),
                        self.writer(service=service),
                    ]
                )
            yield PluginTurn(
                tools=[GithubTool(service=service)],
                servers=servers,
                bindings={
                    COMMENT.name: ToolBinding(
                        input_model=GithubCommentInput, constraints=scope, receipt=receipts.comment
                    ),
                    "github_create_branch": ToolBinding(
                        input_model=GithubBranchCreate, constraints=(*scope, branch)
                    ),
                    "github_create_commit_on_branch": ToolBinding(
                        input_model=GithubCommitChanges,
                        constraints=(*scope, branch),
                        resource=ResourceRule(
                            argument="repo", lookup=service.default_branch, different_from="branch"
                        ),
                    ),
                    "github_create_pull_request": ToolBinding(
                        input_model=GithubPullRequestOpen,
                        constraints=(*scope, ArgumentRule(argument="head", prefix=prefix)),
                        enforced={"draft": True} if settings.draft_only else {},
                        receipt=receipts.opened,
                    ),
                    "github_pull_request_review_write": ToolBinding(
                        input_model=GithubPullRequestReview,
                        constraints=(*scope, ArgumentRule(argument="event", values=frozenset(events))),
                        receipt=receipts.reviewed,
                    ),
                },
                instructions=render(
                    template=TEMPLATE,
                    owner=connection.settings.owner,
                    repositories=settings.repositories,
                    prefix=prefix,
                    draft_only=settings.draft_only,
                    approvals=settings.approvals,
                ),
            )

    def setup(self, connections: ConnectionDep, registry: BotRegistryDep) -> GithubSetupProtocol:
        settings = self.runtime.settings
        return GithubSetupService(
            api=self.api,
            connections=connections,
            registry=registry,
            secrets=SecretSeal(key=settings.secret_key),
            public_url=settings.public_url,
            web_url=self.settings.web_url,
        )

    @property
    def api(self) -> GithubApi:
        if self._api is None:
            raise PluginRegistrationError(f"plugin {self.name!r} hasn't started")
        return self._api
