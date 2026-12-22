from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from pathlib import Path
from typing import ClassVar, override

import httpx2
from fastapi import Request, Response, status
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.prompts import render, template_environment
from tanuki.models.bot import Bot
from tanuki.plugin.ingress import EventSource, Ingress, read_body
from tanuki.plugin.integration import ActiveConnection, IntegrationPlugin
from tanuki.plugin.roles import Observer
from tanuki.plugin.turn import PluginTurn, ResourceRule, ToolRequirements
from tanuki.plugins.integrations.sentry.client import SentryClient
from tanuki.plugins.integrations.sentry.events import (
    SentryIssueAssigned,
    SentryIssueRegressed,
    SentryIssueStatusChanged,
    SentryNoteAdded,
)
from tanuki.plugins.integrations.sentry.schema import (
    PLUGIN_NAME,
    SentryBotSettings,
    SentryCredential,
    SentrySettings,
    SentryWebhookSettings,
)
from tanuki.plugins.integrations.sentry.service import SentryService
from tanuki.plugins.integrations.sentry.tools import SentryReadTool, SentryWriteTool
from tanuki.plugins.integrations.sentry.webhook import regressions
from tanuki.queries.connection import find_bot_connection
from tanuki.schema.events.base import Event
from tanuki.schema.subscription import SubscriptionCreate, SubscriptionOperator
from tanuki.tools.base import Tool, ToolContext

TEMPLATE = template_environment(directory=Path(__file__).resolve().parent / "prompts").get_template(
    "sentry.md.j2"
)
API_PATH = "api/0/"

type SentryConnection = ActiveConnection[SentryCredential, SentrySettings, SentryBotSettings]


class SentryPlugin(
    IntegrationPlugin[SentryCredential, SentrySettings, SentryBotSettings], EventSource, Observer
):
    permissions = (
        *SentryReadTool.permissions,
        *SentryWriteTool.permissions,
    )
    name: ClassVar[str] = PLUGIN_NAME
    simulation_tools = (SentryReadTool,)
    description: ClassVar[str] = "Sentry: find errors and read their stack traces, tags and breadcrumbs"
    events: ClassVar[tuple[type[Event], ...]] = (
        SentryIssueStatusChanged,
        SentryIssueAssigned,
        SentryNoteAdded,
        SentryIssueRegressed,
    )
    supports_external_delivery: ClassVar[bool] = True
    credential_model = SentryCredential
    settings_model = SentrySettings
    bot_settings_model = SentryBotSettings

    def __init__(self, timeout: float = 30, transport: httpx2.AsyncBaseTransport | None = None) -> None:
        self.timeout = timeout
        self.transport = transport
        self.webhook = SentryWebhookSettings().webhook

    @override
    def offers_signal(self, event_type: str) -> bool:
        return self.webhook is not None and event_type == SentryIssueRegressed.type

    @override
    async def receive(self, request: Request, db: AsyncSession) -> Ingress:
        if self.webhook is None:
            return Ingress(response=Response(status_code=status.HTTP_404_NOT_FOUND), events=[])
        events = await regressions(
            db=db,
            webhook=self.webhook,
            body=await read_body(request=request, limit=2_097_152),
            signature=request.headers.get("sentry-hook-signature", ""),
            resource=request.headers.get("sentry-hook-resource", ""),
        )
        return Ingress(response=Response(status_code=status.HTTP_200_OK), events=events)

    @override
    async def can_observe(self, db: AsyncSession, bot: Bot, draft: SubscriptionCreate) -> str | None:
        assignment = await find_bot_connection(db=db, bot_id=bot.id, plugin=self.name)
        if self.webhook is None or not assignment or not self.offers_signal(event_type=draft.event_type):
            return "Configure the Sentry regression webhook and connect this bot."
        settings = SentrySettings.model_validate(assignment.connection.settings)
        if settings.organization != self.webhook.organization:
            return "The webhook and connection must use the same organization."
        projects = SentryBotSettings.model_validate(assignment.settings).projects
        for condition in draft.filter.conditions:
            if condition.operator != SubscriptionOperator.EQUALS:
                continue
            if condition.field == "organization" and condition.value != settings.organization:
                return "Choose the connected Sentry organization."
            if condition.field == "project" and projects and condition.value not in projects:
                return "Choose a project available to this bot."
            if condition.field == "bot_id" and condition.value != str(bot.id):
                return "Sentry regression events belong to the connected bot."
        return None

    credential_bound_fields = ("base_url",)

    def _client(self, credential: SentryCredential, settings: SentrySettings) -> httpx2.AsyncClient:
        return httpx2.AsyncClient(
            base_url=f"{str(settings.base_url).rstrip('/')}/{API_PATH}",
            headers={"Authorization": f"Bearer {credential.token.get_secret_value()}"},
            timeout=self.timeout,
            transport=self.transport,
        )

    @override
    async def check_connection(self, credential: SentryCredential, settings: SentrySettings) -> None:
        async with self._client(credential=credential, settings=settings) as http:
            await SentryClient(http=http, organization=settings.organization).list_projects()

    @asynccontextmanager
    @override
    async def integrate(
        self, db: AsyncSession, context: ToolContext, connection: SentryConnection
    ) -> AsyncGenerator[PluginTurn]:
        settings = connection.settings

        async with self._client(credential=connection.credential, settings=settings) as http:
            service = SentryService(
                client=SentryClient(http=http, organization=settings.organization),
                projects=connection.bot_settings.projects,
            )
            tools: list[Tool] = [SentryReadTool(service=service)]

            if not settings.read_only:
                tools.append(
                    SentryWriteTool(
                        service=service, connection_id=connection.id, organization=settings.organization
                    )
                )

            rule = ResourceRule(
                argument="issue",
                lookup=service.issue_project,
                values=frozenset(connection.bot_settings.projects) or None,
            )
            yield PluginTurn(
                requirements={
                    item.name: ToolRequirements(resource=rule) for item in SentryWriteTool.permissions
                },
                tools=tools,
                instructions=render(
                    template=TEMPLATE,
                    organization=settings.organization,
                    projects=connection.bot_settings.projects,
                    read_only=settings.read_only,
                    webhook=self.webhook is not None and self.webhook.organization == settings.organization,
                ),
            )
