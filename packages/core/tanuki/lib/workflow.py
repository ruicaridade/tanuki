from abc import abstractmethod
from collections.abc import Awaitable, Callable
from contextlib import AbstractAsyncContextManager
from typing import TYPE_CHECKING, ClassVar, override

from pydantic import BaseModel, ValidationError
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.connection import ConnectionChangedError
from tanuki.lib.events import EventSink
from tanuki.lib.injection import inject
from tanuki.lib.plugin import ActiveConnection, IntegrationPlugin, WorkflowAction
from tanuki.models.bot import Bot
from tanuki.proto import ConnectionResolverProtocol
from tanuki.queries.bot import get_bot_by_id
from tanuki.queries.connection import find_bot_connection
from tanuki.queries.control import find_control
from tanuki.schema.connection import BotConnectionVersion
from tanuki.schema.control import ControlUpdate
from tanuki.schema.events.base import Event
from tanuki.schema.permission import Decision, ToolPermission
from tanuki.schema.workflow import WorkflowDelivery, WorkflowInvocation, WorkflowWriteRequested

if TYPE_CHECKING:
    from tanuki.tools.base import ToolContext


class IntegrationAction[Credential: BaseModel, Settings: BaseModel, BotSettings: BaseModel](
    IntegrationPlugin[Credential, Settings, BotSettings], WorkflowAction
):
    delivery_permission: ClassVar[ToolPermission]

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

        binding = BotConnectionVersion.model_validate(assignment, from_attributes=True)
        stored = await find_control(db=db, bot_id=bot.id)
        if stored is None or stored.paused:
            return None
        policy = ControlUpdate.model_validate(stored, from_attributes=True)
        if (
            policy.decision(plugin=self.name, tool=self.delivery_permission.name, binding=binding)
            != Decision.ALLOW
        ):
            return None

        try:
            return await self.prepare(
                db=db,
                binding=binding,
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

    async def delivery_target(
        self, connections: ConnectionResolverProtocol, events: EventSink
    ) -> tuple[Bot, ActiveConnection[Credential, Settings, BotSettings]]:
        event = events.cause
        if not isinstance(event, WorkflowWriteRequested) or type(event) not in self.events:
            raise ConnectionChangedError()
        connection = await connections.resolve_assignment(plugin=self.name, binding=event.binding)
        bot = await get_bot_by_id(db=events.db, bot_id=event.binding.bot_id)
        return bot, self.active_connection(connection=connection)

    def turn_service[Service](
        self,
        *,
        provider: Callable[..., Awaitable[Service]],
        target: Callable[..., Awaitable[tuple[Bot, ActiveConnection[Credential, Settings, BotSettings]]]],
        context: ToolContext,
        connection: ActiveConnection[Credential, Settings, BotSettings],
    ) -> AbstractAsyncContextManager[Service]:
        async def current() -> tuple[Bot, ActiveConnection[Credential, Settings, BotSettings]]:
            return context.bot, connection

        return inject(
            provider=provider, runtime=self.runtime, events=context.events, overrides={target: current}
        )
