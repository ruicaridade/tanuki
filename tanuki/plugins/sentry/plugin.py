from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from pathlib import Path
from typing import ClassVar, override

import httpx2
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.plugin import ActiveConnection, IntegrationPlugin, PluginTurn
from tanuki.lib.prompts import render, template_environment
from tanuki.plugins.sentry.client import SentryClient
from tanuki.plugins.sentry.events import SentryIssueAssigned, SentryIssueStatusChanged, SentryNoteAdded
from tanuki.plugins.sentry.schema import PLUGIN_NAME, SentryBotSettings, SentryCredential, SentrySettings
from tanuki.plugins.sentry.service import SentryService
from tanuki.plugins.sentry.tools import SentryReadTool, SentryWriteTool
from tanuki.schema.events.base import Event
from tanuki.tools.base import Tool, ToolContext

TEMPLATE = template_environment(directory=Path(__file__).resolve().parent / "prompts").get_template(
    "sentry.md.j2"
)
API_PATH = "api/0/"

type SentryConnection = ActiveConnection[SentryCredential, SentrySettings, SentryBotSettings]


class SentryPlugin(IntegrationPlugin[SentryCredential, SentrySettings, SentryBotSettings]):
    name: ClassVar[str] = PLUGIN_NAME
    description: ClassVar[str] = "Sentry: find errors and read their stack traces, tags and breadcrumbs"
    events: ClassVar[tuple[type[Event], ...]] = (
        SentryIssueStatusChanged,
        SentryIssueAssigned,
        SentryNoteAdded,
    )
    credential_model = SentryCredential
    settings_model = SentrySettings
    bot_settings_model = SentryBotSettings

    def __init__(self, timeout: float = 30, transport: httpx2.AsyncBaseTransport | None = None) -> None:
        self.timeout = timeout
        self.transport = transport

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

            yield PluginTurn(
                tools=tools,
                instructions=render(
                    template=TEMPLATE,
                    organization=settings.organization,
                    projects=connection.bot_settings.projects,
                    read_only=settings.read_only,
                ),
            )
