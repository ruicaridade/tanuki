import logging
from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from datetime import timedelta
from pathlib import Path
from typing import ClassVar, override

import httpx2
from fastapi import APIRouter
from pydantic_ai import RunContext
from pydantic_ai.mcp import MCPToolset
from pydantic_ai.tools import ToolDefinition
from pydantic_ai.toolsets import AbstractToolset
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.dependencies import BotRegistryDep, ConnectionDep
from tanuki.lib.plugin import IntegrationPlugin, PluginTurn
from tanuki.lib.prompts import render, template_environment
from tanuki.lib.runtime import TanukiRuntime
from tanuki.lib.secrets import SecretSeal
from tanuki.plugins.github.api import HTTP_LOGGER, GithubApi, GithubConnection, ManifestCodeFilter
from tanuki.plugins.github.errors import (
    GithubApiError,
    GithubCredentialError,
    GithubInstallationNotFoundError,
)
from tanuki.plugins.github.events import (
    GithubCommentCreated,
    GithubCommitCreated,
    GithubPullRequestOpened,
    GithubReviewSubmitted,
)
from tanuki.plugins.github.proto import GithubSetupProtocol
from tanuki.plugins.github.router import create_router
from tanuki.plugins.github.schema import (
    PLUGIN_NAME,
    GithubBotSettings,
    GithubConnectionSettings,
    GithubCredential,
)
from tanuki.plugins.github.service import CLONE_VARIABLE, GithubService, GithubSetupService
from tanuki.plugins.github.settings import GithubSettings
from tanuki.plugins.github.tools import GithubCloneTool, GithubTool
from tanuki.schema.bot import BotBuiltinTool
from tanuki.schema.events.base import Event
from tanuki.tools.base import Tool, ToolContext

PROMPTS = template_environment(directory=Path(__file__).resolve().parent / "prompts")
TEMPLATE = PROMPTS.get_template("github.md.j2")
UNAVAILABLE_TEMPLATE = PROMPTS.get_template("unavailable.md.j2")
TOKEN_SLACK = timedelta(minutes=2)


class GithubPlugin(IntegrationPlugin[GithubCredential, GithubConnectionSettings, GithubBotSettings]):
    name: ClassVar[str] = PLUGIN_NAME
    description: ClassVar[str] = (
        "GitHub, as the bot's own GitHub App: read code, issues and pull requests, clone repositories, "
        "commit to the bot's branches, open pull requests, review and comment"
    )
    events: ClassVar[tuple[type[Event], ...]] = (
        GithubCommitCreated,
        GithubPullRequestOpened,
        GithubReviewSubmitted,
        GithubCommentCreated,
    )
    credential_model = GithubCredential
    settings_model = GithubConnectionSettings
    bot_settings_model = GithubBotSettings
    api: GithubApi | None = None

    def __init__(
        self, settings: GithubSettings | None = None, transport: httpx2.AsyncBaseTransport | None = None
    ) -> None:
        self.settings = settings
        self.transport = transport

    @asynccontextmanager
    @override
    async def lifespan(self, runtime: TanukiRuntime) -> AsyncGenerator[None]:
        settings = self._settings()
        requests = logging.getLogger(HTTP_LOGGER)
        redaction = ManifestCodeFilter()

        requests.addFilter(redaction)

        async with httpx2.AsyncClient(timeout=settings.timeout, transport=self.transport) as client:
            self.api = GithubApi(
                client=client,
                api_url=settings.api_url,
                graphql_url=settings.graphql_url,
                margin=timedelta(seconds=runtime.settings.turn_timeout) + TOKEN_SLACK,
            )

            try:
                yield
            finally:
                self.api = None
                requests.removeFilter(redaction)

    @override
    def routers(self) -> list[APIRouter]:
        return [create_router(setup=self.setup, owner=lambda: self._settings().owner)]

    @override
    async def check_connection(
        self, credential: GithubCredential, settings: GithubConnectionSettings
    ) -> None:
        await self._started().find_installation(credential=credential, owner=settings.owner)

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

        settings = self._settings()
        service = GithubService(
            api=self._started(),
            connection=connection,
            bot=context.bot,
            events=context.events,
            web_url=settings.web_url,
        )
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
            api=self._started(),
            connections=connections,
            registry=registry,
            secrets=SecretSeal(key=settings.secret_key),
            public_url=settings.public_url,
            web_url=self._settings().web_url,
        )

    def _settings(self) -> GithubSettings:
        if self.settings is None:
            self.settings = GithubSettings()

        return self.settings

    def _started(self) -> GithubApi:
        if self.api is None:
            raise PluginRegistrationError(f"plugin {self.name!r} hasn't started")

        return self.api


def _read_only(context: RunContext[None], definition: ToolDefinition) -> bool:
    return definition.annotations is not None and definition.annotations.read_only is True
