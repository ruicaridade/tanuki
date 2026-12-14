from abc import abstractmethod
from typing import override

from pydantic import BaseModel, ValidationError
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.events import EventSink
from tanuki.lib.plugin import ActiveConnection, IntegrationPlugin, WorkflowAction
from tanuki.models.bot import Bot
from tanuki.proto import ConnectionResolverProtocol
from tanuki.queries.connection import find_bot_connection
from tanuki.schema.connection import BotConnectionVersion
from tanuki.schema.events.base import Event
from tanuki.schema.workflow import WorkflowDelivery, WorkflowInvocation, WorkflowWriteRequested


class IntegrationAction[Credential: BaseModel, Settings: BaseModel, BotSettings: BaseModel](
    IntegrationPlugin[Credential, Settings, BotSettings], WorkflowAction
):
    @abstractmethod
    async def prepare(
        self,
        *,
        db: AsyncSession,
        binding: BotConnectionVersion,
        settings: Settings,
        bot_settings: BotSettings,
        delivery: WorkflowDelivery,
    ) -> WorkflowWriteRequested | None: ...

    async def _plan(
        self, db: AsyncSession, bot: Bot, delivery: WorkflowDelivery
    ) -> WorkflowWriteRequested | None:
        assignment = await find_bot_connection(db=db, bot_id=bot.id, plugin=self.name)
        if not assignment:
            return None

        try:
            return await self.prepare(
                db=db,
                binding=BotConnectionVersion.model_validate(assignment, from_attributes=True),
                settings=self.settings_model.model_validate(assignment.connection.settings),
                bot_settings=self.bot_settings_model.model_validate(assignment.settings),
                delivery=delivery,
            )
        except ValidationError:
            return None

    @override
    async def accepts_target(self, events: EventSink, bot: Bot, target: str, title: str) -> bool:
        delivery = WorkflowDelivery(target=target, text="Preview", title=title)
        return await self._plan(db=events.db, bot=bot, delivery=delivery) is not None

    @override
    async def plan_action(
        self, events: EventSink, bot: Bot, target: str, invocation: WorkflowInvocation, source: Event | None
    ) -> WorkflowWriteRequested | None:
        delivery = WorkflowDelivery(
            target=target,
            text=invocation.text(),
            title=invocation.title,
            source_id=source.id if source else None,
        )
        return await self._plan(db=events.db, bot=bot, delivery=delivery)

    async def delivery_connection(
        self, connections: ConnectionResolverProtocol, event: WorkflowWriteRequested
    ) -> ActiveConnection[Credential, Settings, BotSettings]:
        connection = await connections.resolve_assignment(plugin=self.name, binding=event.binding)
        return self.active_connection(connection=connection)
