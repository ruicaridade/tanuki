from abc import ABC, abstractmethod
from collections.abc import Awaitable, Callable
from contextlib import AbstractAsyncContextManager
from dataclasses import dataclass
from typing import TYPE_CHECKING, ClassVar, override
from uuid import UUID

from pydantic import BaseModel
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.connection import ConnectionCheckError
from tanuki.models.bot import Bot
from tanuki.plugin.base import Plugin
from tanuki.plugin.turn import PluginTurn
from tanuki.plugin.workflow import WorkflowAction
from tanuki.schema.connection import ConnectionTypeListItem, UnsealedConnection
from tanuki.schema.events.base import Event
from tanuki.schema.permission import ToolPermission
from tanuki.schema.workflow import WorkflowInvocation

if TYPE_CHECKING:
    from tanuki.lib.engine.events import EventSink
    from tanuki.tools.base import ToolContext
from typing import TYPE_CHECKING

from pydantic import ValidationError

from tanuki.errors.connection import ConnectionChangedError
from tanuki.lib.engine.events import EventSink
from tanuki.proto import ConnectionResolverProtocol
from tanuki.queries.bot import get_bot_by_id
from tanuki.queries.connection import find_bot_connection
from tanuki.queries.control import find_control
from tanuki.schema.connection import BotConnectionVersion
from tanuki.schema.control import ControlUpdate
from tanuki.schema.permission import Decision
from tanuki.schema.workflow import WorkflowDelivery, WorkflowWriteRequested

if TYPE_CHECKING:
    from tanuki.tools.base import ToolContext


@dataclass(frozen=True)
class ActiveConnection[Credential: BaseModel, Settings: BaseModel, BotSettings: BaseModel]:
    id: UUID
    name: str
    credential: Credential
    settings: Settings
    bot_settings: BotSettings


class IntegrationPlugin[Credential: BaseModel, Settings: BaseModel, BotSettings: BaseModel](Plugin, ABC):
    description: ClassVar[str]
    credential_model: type[Credential]
    settings_model: type[Settings]
    bot_settings_model: type[BotSettings]

    credential_bound_fields: ClassVar[tuple[str, ...]] = ()

    async def check_connection(self, credential: Credential, settings: Settings) -> None:
        raise ConnectionCheckError()

    def describe(self) -> ConnectionTypeListItem:
        return ConnectionTypeListItem(
            plugin=self.name,
            description=self.description,
            checkable=type(self).check_connection is not IntegrationPlugin.check_connection,
            credential_schema=self.credential_model.model_json_schema(),
            settings_schema=self.settings_model.model_json_schema(),
            bot_settings_schema=self.bot_settings_model.model_json_schema(),
        )

    def connect(
        self, db: AsyncSession, context: ToolContext, connection: UnsealedConnection
    ) -> AbstractAsyncContextManager[PluginTurn]:
        return self.integrate(
            db=db,
            context=context,
            connection=self.active_connection(connection=connection),
        )

    @classmethod
    def active_connection(
        cls, connection: UnsealedConnection
    ) -> ActiveConnection[Credential, Settings, BotSettings]:
        return ActiveConnection(
            id=connection.id,
            name=connection.name,
            credential=cls.credential_model.model_validate(connection.credential),
            settings=cls.settings_model.model_validate(connection.settings),
            bot_settings=cls.bot_settings_model.model_validate(connection.bot_settings),
        )

    @abstractmethod
    def integrate(
        self,
        db: AsyncSession,
        context: ToolContext,
        connection: ActiveConnection[Credential, Settings, BotSettings],
    ) -> AbstractAsyncContextManager[PluginTurn]: ...


type AnyIntegration = IntegrationPlugin[BaseModel, BaseModel, BaseModel]


class IntegrationAction[Credential: BaseModel, Settings: BaseModel, BotSettings: BaseModel](
    IntegrationPlugin[Credential, Settings, BotSettings], WorkflowAction
):
    name: ClassVar[str]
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

    @classmethod
    async def delivery_target(
        cls, connections: ConnectionResolverProtocol, events: EventSink
    ) -> tuple[Bot, ActiveConnection[Credential, Settings, BotSettings]]:
        event = events.cause
        if not isinstance(event, WorkflowWriteRequested) or type(event) not in cls.events:
            raise ConnectionChangedError()
        connection = await connections.resolve_assignment(plugin=cls.name, binding=event.binding)
        bot = await get_bot_by_id(db=events.db, bot_id=event.binding.bot_id)
        return bot, cls.active_connection(connection=connection)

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

        return self.inject(provider=provider, events=context.events, overrides={target: current})
