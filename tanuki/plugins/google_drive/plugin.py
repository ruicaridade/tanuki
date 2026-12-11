import logging
from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from datetime import timedelta
from pathlib import Path
from typing import ClassVar, override

import httpx2
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.plugin import ActiveConnection, IntegrationPlugin, PluginTurn
from tanuki.lib.prompts import render, template_environment
from tanuki.lib.runtime import TanukiRuntime
from tanuki.plugins.google_drive.auth import GoogleServiceAccount, GoogleTokens
from tanuki.plugins.google_drive.client import HTTP_LOGGER, GoogleDriveClient, GoogleQueryFilter
from tanuki.plugins.google_drive.events import (
    GoogleDocCreated,
    GoogleDriveCommentAdded,
    GoogleDriveFileUpdated,
    GoogleDriveFileUploaded,
)
from tanuki.plugins.google_drive.pdf import PDF_LOGGER
from tanuki.plugins.google_drive.schema import (
    PLUGIN_NAME,
    GoogleDriveBotSettings,
    GoogleDriveCredential,
    GoogleDriveSettings,
)
from tanuki.plugins.google_drive.service import GoogleDriveService
from tanuki.plugins.google_drive.tools import GoogleDriveReadTool, GoogleDriveWriteTool
from tanuki.schema.events.base import Event
from tanuki.tools.base import Tool, ToolContext

TEMPLATE = template_environment(directory=Path(__file__).resolve().parent / "prompts").get_template(
    "google_drive.md.j2"
)
READ_SCOPE = "https://www.googleapis.com/auth/drive.readonly"
WRITE_SCOPE = "https://www.googleapis.com/auth/drive"
TOKEN_SLACK = timedelta(minutes=2)

type GoogleDriveConnection = ActiveConnection[
    GoogleDriveCredential, GoogleDriveSettings, GoogleDriveBotSettings
]


class GoogleDrivePlugin(
    IntegrationPlugin[GoogleDriveCredential, GoogleDriveSettings, GoogleDriveBotSettings]
):
    name: ClassVar[str] = PLUGIN_NAME
    description: ClassVar[str] = (
        "Google Drive through a service account: search and read Docs, Sheets, Slides, Office files and "
        "PDFs with their comments and suggestions, move files to and from the bot's workspace, and "
        "optionally upload, replace, create Docs and comment"
    )
    events: ClassVar[tuple[type[Event], ...]] = (
        GoogleDocCreated,
        GoogleDriveCommentAdded,
        GoogleDriveFileUploaded,
        GoogleDriveFileUpdated,
    )
    credential_model = GoogleDriveCredential
    settings_model = GoogleDriveSettings
    bot_settings_model = GoogleDriveBotSettings
    tokens: GoogleTokens | None = None

    def __init__(
        self,
        api_url: str = "https://www.googleapis.com/",
        oauth_url: str = "https://oauth2.googleapis.com/token",
        timeout: float = 30,
        transport: httpx2.AsyncBaseTransport | None = None,
    ) -> None:
        self.api_url = api_url
        self.oauth_url = oauth_url
        self.timeout = timeout
        self.transport = transport

    @asynccontextmanager
    @override
    async def lifespan(self, runtime: TanukiRuntime) -> AsyncGenerator[None]:
        requests = logging.getLogger(HTTP_LOGGER)
        redaction = GoogleQueryFilter()
        requests.addFilter(redaction)
        parser = logging.getLogger(PDF_LOGGER)
        parser_level = parser.level
        parser.setLevel(logging.CRITICAL)
        self.tokens = GoogleTokens(
            token_url=self.oauth_url,
            margin=timedelta(seconds=runtime.settings.turn_timeout) + TOKEN_SLACK,
        )

        try:
            yield
        finally:
            self.tokens = None
            requests.removeFilter(redaction)
            parser.setLevel(parser_level)

    @asynccontextmanager
    @override
    async def integrate(
        self, db: AsyncSession, context: ToolContext, connection: GoogleDriveConnection
    ) -> AsyncGenerator[PluginTurn]:
        settings = connection.settings
        account = GoogleServiceAccount(
            connection_id=connection.id,
            credential=connection.credential,
            subject=settings.subject,
            scope=READ_SCOPE if settings.read_only else WRITE_SCOPE,
        )

        async with httpx2.AsyncClient(
            base_url=self.api_url, timeout=self.timeout, transport=self.transport
        ) as http:
            service = GoogleDriveService(
                client=GoogleDriveClient(http=http, tokens=self._started(), account=account),
                drives=connection.bot_settings.drives,
                all_drives=connection.bot_settings.all_drives,
            )
            tools: list[Tool] = [GoogleDriveReadTool(service=service)]

            if not settings.read_only:
                tools.append(GoogleDriveWriteTool(service=service, connection_id=connection.id))

            yield PluginTurn(
                tools=tools,
                instructions=render(
                    template=TEMPLATE,
                    subject=settings.subject,
                    client_email=connection.credential.client_email,
                    drives=connection.bot_settings.drives,
                    all_drives=connection.bot_settings.all_drives,
                    read_only=settings.read_only,
                ),
            )

    def _started(self) -> GoogleTokens:
        if self.tokens is None:
            raise PluginRegistrationError(f"plugin {self.name!r} hasn't started")

        return self.tokens
