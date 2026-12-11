from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from pathlib import Path
from typing import ClassVar, override

import httpx2
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.plugin import ActiveConnection, IntegrationPlugin, PluginTurn
from tanuki.lib.prompts import render, template_environment
from tanuki.plugins.datadog.client import DatadogApi
from tanuki.plugins.datadog.schema import (
    PLUGIN_NAME,
    DatadogBotSettings,
    DatadogCredential,
    DatadogSettings,
)
from tanuki.plugins.datadog.tools import DatadogTool
from tanuki.tools.base import ToolContext

TEMPLATE = template_environment(directory=Path(__file__).resolve().parent / "prompts").get_template(
    "datadog.md.j2"
)


class DatadogPlugin(IntegrationPlugin[DatadogCredential, DatadogSettings, DatadogBotSettings]):
    name: ClassVar[str] = PLUGIN_NAME
    description: ClassVar[str] = (
        "Read-only Datadog: logs, APM spans and traces, metrics, monitors and Error Tracking issues"
    )
    credential_model = DatadogCredential
    settings_model = DatadogSettings
    bot_settings_model = DatadogBotSettings

    def __init__(self, transport: httpx2.AsyncBaseTransport | None = None, timeout: float = 30) -> None:
        self.transport = transport
        self.timeout = timeout

    @asynccontextmanager
    @override
    async def integrate(
        self,
        db: AsyncSession,
        context: ToolContext,
        connection: ActiveConnection[DatadogCredential, DatadogSettings, DatadogBotSettings],
    ) -> AsyncGenerator[PluginTurn]:
        site = connection.settings.site
        defaults = connection.bot_settings

        async with httpx2.AsyncClient(
            base_url=f"https://api.{site}",
            headers={
                "DD-API-KEY": connection.credential.api_key.get_secret_value(),
                "DD-APPLICATION-KEY": connection.credential.application_key.get_secret_value(),
                "accept": "application/json",
            },
            timeout=self.timeout,
            transport=self.transport,
        ) as client:
            yield PluginTurn(
                tools=[DatadogTool(api=DatadogApi(client=client), defaults=defaults)],
                instructions=render(template=TEMPLATE, site=site, service=defaults.service, env=defaults.env),
            )
