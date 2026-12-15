import logging
import re
from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from datetime import timedelta
from pathlib import Path
from typing import Annotated, ClassVar, override

import httpx2
from fastapi import APIRouter, Depends
from pydantic_ai import RunContext
from pydantic_ai.mcp import MCPToolset
from pydantic_ai.tools import ToolDefinition
from pydantic_ai.toolsets import AbstractToolset
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.dependencies import BotRegistryDep, ConnectionDep, ConnectionResolverDep
from tanuki.lib.hooks import HookContext, hook
from tanuki.lib.plugin import PluginTurn
from tanuki.lib.prompts import render, template_environment
from tanuki.lib.runtime import TanukiRuntime
from tanuki.lib.secrets import SecretSeal
from tanuki.lib.state import CurrentRuntime, EventSinkDep
from tanuki.lib.workflow import IntegrationAction
from tanuki.models.bot import Bot
from tanuki.plugins.github.api import HTTP_LOGGER, GithubApi, GithubConnection, ManifestCodeFilter
from tanuki.plugins.github.errors import (
    GithubApiError,
    GithubCredentialError,
    GithubInstallationNotFoundError,
)
from tanuki.plugins.github.events import (
    GithubCommentCreated,
    GithubCommentRequested,
    GithubCommitCreated,
    GithubPullRequestOpened,
    GithubReviewSubmitted,
)
from tanuki.plugins.github.proto import GithubSetupProtocol, GithubWriteProtocol
from tanuki.plugins.github.router import create_router
from tanuki.plugins.github.schema import (
    PLUGIN_NAME,
    GithubBotSettings,
    GithubCommentPost,
    GithubConnectionSettings,
    GithubCredential,
)
from tanuki.plugins.github.service import CLONE_VARIABLE, GithubService, GithubSetupService
from tanuki.plugins.github.settings import GithubSettings
from tanuki.plugins.github.tools import GithubCloneTool, GithubTool
from tanuki.schema.bot import BotBuiltinTool
from tanuki.schema.connection import BotConnectionVersion
from tanuki.schema.events.base import Event
from tanuki.schema.workflow import WorkflowDelivery
from tanuki.tools.base import Tool, ToolContext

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
    return GithubService(
        api=plugin.api, connection=connection, bot=bot, events=events, web_url=plugin.settings.web_url
    )


GithubWriteDep = Annotated[GithubWriteProtocol, Depends(get_github)]


class GithubPlugin(IntegrationAction[GithubCredential, GithubConnectionSettings, GithubBotSettings]):
    name: ClassVar[str] = PLUGIN_NAME
    delivery_receipt = GithubCommentCreated
    action_label = "GitHub comment"
    target_hint = "Paste an issue or pull request link, or enter owner/repository#123."
    description: ClassVar[str] = (
        "GitHub, as the bot's own GitHub App: read code, issues and pull requests, clone repositories, "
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

    @hook(GithubCommentRequested, name="post_comment", external_write=True)
    async def post_comment(
        self, event: GithubCommentRequested, context: HookContext, github: GithubWriteDep
    ) -> None:
        await github.comment(request=event.draft)

    @asynccontextmanager
    @override
    async def integrate(
        self, db: AsyncSession, context: ToolContext, connection: GithubConnection
    ) -> AsyncGenerator[PluginTurn]:
        if connection.settings.bot_id != context.bot.id:
            yield PluginTurn(
                instructions=render(
                    template=UNAVAILABLE_TEMPLATE,
                    reason=f"connection {connection.name!r} is another bot's GitHub App, "
                    "and an App is one bot's identity",
                )
            )
            return

        settings = self.settings
        async with self.turn_service(
            provider=get_github, target=get_github_target, context=context, connection=connection
        ) as service:
            clone = BotBuiltinTool.SHELL in context.bot.config.builtin_tools

            try:
                clone_token = await service.clone_token() if clone else None
                read_token = await service.read_token() if settings.mcp_url is not None else None
            except (GithubApiError, GithubCredentialError, GithubInstallationNotFoundError) as error:
                yield PluginTurn(instructions=render(template=UNAVAILABLE_TEMPLATE, reason=str(error)))
                return

            tools: list[Tool] = [GithubTool(service=service)]
            secrets: dict[str, str] = {}
            toolsets: list[AbstractToolset[None]] = []

            if clone_token is not None:
                tools.append(GithubCloneTool(service=service))
                secrets[CLONE_VARIABLE] = clone_token.get_secret_value()

            if settings.mcp_url is not None and read_token is not None:
                toolsets.append(
                    MCPToolset[None](
                        client=settings.mcp_url,
                        id=PLUGIN_NAME,
                        auth=read_token.get_secret_value(),
                        headers={"X-MCP-Readonly": "true", "X-MCP-Toolsets": settings.mcp_toolsets},
                        tool_error_behavior="failed",
                    )
                    .filtered(_read_only)
                    .prefixed(PLUGIN_NAME)
                )

            yield PluginTurn(
                tools=tools,
                toolsets=toolsets,
                secrets=secrets,
                instructions=render(
                    template=TEMPLATE,
                    owner=connection.settings.owner,
                    repositories=connection.bot_settings.repositories,
                    prefix=service.prefix,
                    reads=settings.mcp_url is not None,
                    clone=clone,
                    draft_only=connection.bot_settings.draft_only,
                    approvals=connection.bot_settings.approvals,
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


def _read_only(context: RunContext[None], definition: ToolDefinition) -> bool:
    return definition.annotations is not None and definition.annotations.read_only is True
