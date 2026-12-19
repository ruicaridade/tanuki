from collections.abc import AsyncGenerator, Mapping
from contextlib import asynccontextmanager
from typing import ClassVar, override
from uuid import UUID

from aiobotocore.session import AioSession
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.plugin import Plugin, PluginTurn
from tanuki.lib.runtime import TanukiRuntime
from tanuki.plugins.integrations.aws.settings import MINIMUM_SESSION_DURATION, AwsSettings
from tanuki.plugins.integrations.aws.tokens import SecurityTokens
from tanuki.tools.base import ToolContext


class AwsPlugin(Plugin):
    name: ClassVar[str] = "aws"
    tokens: SecurityTokens | None = None

    def __init__(self, roles: Mapping[UUID, str]) -> None:
        self.roles = dict(roles)

    @asynccontextmanager
    @override
    async def lifespan(self, runtime: TanukiRuntime) -> AsyncGenerator[None]:
        settings = AwsSettings()

        async with AioSession().create_client("sts", region_name=settings.region) as client:
            self.tokens = SecurityTokens(
                client=client,
                region=settings.region or client.meta.region_name,
                duration=_duration(
                    turn_timeout=runtime.settings.turn_timeout,
                    maximum=settings.max_session_duration,
                ),
            )

            try:
                yield
            finally:
                self.tokens = None

    @asynccontextmanager
    @override
    async def turn(self, db: AsyncSession, context: ToolContext) -> AsyncGenerator[PluginTurn]:
        role_arn = self.roles.get(context.bot.id)

        if role_arn is None:
            yield PluginTurn()
            return

        assumed = await self._started().assume(
            bot=context.bot,
            role_arn=role_arn,
            session_id=context.session_id,
            initiator_user_id=context.initiator_user_id,
        )
        yield PluginTurn(environment=assumed.environment, secrets=assumed.secrets)

    def _started(self) -> SecurityTokens:
        if self.tokens is None:
            raise PluginRegistrationError(f"plugin {self.name!r} hasn't started")

        return self.tokens


def _duration(turn_timeout: int, maximum: int) -> int:
    return min(max(turn_timeout, MINIMUM_SESSION_DURATION), maximum)
