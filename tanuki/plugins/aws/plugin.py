from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from typing import ClassVar, override

from aiobotocore.session import AioSession
from fastapi import APIRouter
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.plugin import Plugin, PluginTurn
from tanuki.lib.runtime import TanukiRuntime
from tanuki.plugins.aws.events import AwsRoleAssigned, AwsRoleRemoved
from tanuki.plugins.aws.router import create_router
from tanuki.plugins.aws.schema import PLUGIN_NAME
from tanuki.plugins.aws.service import BotRoleService
from tanuki.plugins.aws.settings import MINIMUM_SESSION_DURATION, AwsSettings
from tanuki.plugins.aws.tokens import SecurityTokens
from tanuki.schema.events.base import Event
from tanuki.services.events import EventSink
from tanuki.tools.base import ToolContext


class AwsPlugin(Plugin):
    name: ClassVar[str] = PLUGIN_NAME
    events: ClassVar[tuple[type[Event], ...]] = (AwsRoleAssigned, AwsRoleRemoved)
    tokens: SecurityTokens | None = None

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

    @override
    def routers(self) -> list[APIRouter]:
        return [create_router(services=self.service)]

    @asynccontextmanager
    @override
    async def turn(self, db: AsyncSession, context: ToolContext) -> AsyncGenerator[PluginTurn]:
        role = await self.service(db=db, events=context.events).find_role(bot=context.bot)

        if role is None:
            yield PluginTurn()
            return

        yield PluginTurn(
            environment=await self._started().assume(
                bot=context.bot,
                role_arn=role.role_arn,
                session_id=context.session_id,
                initiator_user_id=context.initiator_user_id,
            )
        )

    def service(self, db: AsyncSession, events: EventSink) -> BotRoleService:
        return BotRoleService(db=db, events=events)

    def _started(self) -> SecurityTokens:
        if self.tokens is None:
            raise PluginRegistrationError(f"plugin {self.name!r} hasn't started")

        return self.tokens


def _duration(turn_timeout: int, maximum: int) -> int:
    return min(max(turn_timeout, MINIMUM_SESSION_DURATION), maximum)
