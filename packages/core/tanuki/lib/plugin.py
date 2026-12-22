from abc import ABC, abstractmethod
from collections.abc import AsyncGenerator, Awaitable, Callable, Mapping, Sequence
from contextlib import AbstractAsyncContextManager, asynccontextmanager
from dataclasses import dataclass, field
from pathlib import Path
from typing import TYPE_CHECKING, Any, ClassVar, override
from uuid import UUID

import httpx2
from fastapi import APIRouter, Request, Response
from pydantic import BaseModel, SecretStr
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.connection import ConnectionCheckError
from tanuki.errors.hook import HookDefinitionError, ReplyOriginError
from tanuki.errors.plugin import PayloadTooLargeError
from tanuki.lib.hooks import Binding, Hook, HookContext, Hooks, Schedule, Trigger
from tanuki.lib.models import ModelChoice
from tanuki.lib.skill_workspace import SkillLibrary
from tanuki.lib.turn_workspace import PrepareWorkspace
from tanuki.models.bot import Bot
from tanuki.proto import ReplyProtocol, SupportsCommands
from tanuki.schema.access import TurnInitiator
from tanuki.schema.connection import ConnectionTypeListItem, JsonObject, UnsealedConnection
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import (
    BotTurnCompleted,
    BotTurnEvent,
    BotTurnFailed,
    BotTurnSkipped,
    TurnDelivery,
    TurnSkipReason,
)
from tanuki.schema.harness import HarnessMessage, HarnessResult
from tanuki.schema.identity import VerifiedIdentity
from tanuki.schema.mcp import McpResult
from tanuki.schema.permission import ArgumentRule, ToolPermission
from tanuki.schema.skill import SkillGroup, SkillScope
from tanuki.schema.subscription import SubscriptionCreate
from tanuki.schema.turn import TurnInput
from tanuki.schema.workflow import WorkflowCodePolicy, WorkflowInvocation, WorkflowReceiptMixin
from tanuki_protocol.runtime import HarnessKind

if TYPE_CHECKING:
    from tanuki.lib.context import PluginContext
    from tanuki.lib.events import EventSink
    from tanuki.lib.harness import HarnessTurn
    from tanuki.tools.base import Tool, ToolContext


@dataclass(frozen=True, kw_only=True)
class McpServer:
    url: str
    prefix: str
    token: SecretStr | None = None
    issue_token: Callable[[], Awaitable[SecretStr]] | None = None
    headers: Mapping[str, str] = field(default_factory=dict)
    client: httpx2.AsyncClient | None = None
    transport: httpx2.AsyncBaseTransport | None = None
    constraints: tuple[ArgumentRule, ...] = ()
    read_prefixes: tuple[str, ...] = ()
    tools: frozenset[str] | None = None


@dataclass(frozen=True, kw_only=True)
class ResourceFact:
    identity: str
    scope: str
    additional_scopes: tuple[str, ...] = ()


@dataclass(frozen=True, kw_only=True)
class ResourceRule:
    argument: str
    lookup: Callable[[str], Awaitable[str | ResourceFact]]
    values: frozenset[str] | None = None
    different_from: str | None = None


@dataclass(frozen=True, kw_only=True)
class SubscriptionRule:
    event_type: str
    group: str
    target: str


@dataclass(frozen=True, kw_only=True)
class ToolBinding:
    input_model: type[BaseModel] | None = None
    constraints: tuple[ArgumentRule, ...] = ()
    enforced: Mapping[str, str | bool] = field(default_factory=dict)
    resource: ResourceRule | None = None
    subscription: SubscriptionRule | None = None
    receipt: Callable[[JsonObject, McpResult], Event] | None = None


@dataclass
class PluginTurn:
    bindings: Mapping[str, ToolBinding] = field(default_factory=dict)
    tools: list[Tool] = field(default_factory=list)
    servers: list[McpServer] = field(default_factory=list)
    instructions: str | None = None
    skills: list[Path] = field(default_factory=list)
    skill_library: SkillLibrary | None = None
    environment: dict[str, str] = field(default_factory=dict)
    secrets: dict[str, str] = field(default_factory=dict, repr=False)
    messages: list[HarnessMessage] = field(default_factory=list)
    prepare: PrepareWorkspace | None = None


@dataclass(frozen=True, kw_only=True)
class SkillDirectory:
    path: Path
    scope: SkillScope


class Plugin(Hooks):
    permissions: ClassVar[tuple[ToolPermission, ...]] = ()
    skill_directories: ClassVar[tuple[SkillDirectory, ...]] = ()
    events: ClassVar[tuple[type[Event], ...]] = ()
    simulation_tools: ClassVar[tuple[type[Tool], ...]] = ()
    bot_tools: ClassVar[Mapping[str, str]] = dict[str, str]()

    @asynccontextmanager
    async def lifespan(self, tanuki: PluginContext) -> AsyncGenerator[Any]:
        yield

    async def load_schedules(self, db: AsyncSession) -> Sequence[Schedule]:
        return ()

    def routers(self) -> list[APIRouter]:
        return []

    @asynccontextmanager
    async def turn(self, db: AsyncSession, context: ToolContext) -> AsyncGenerator[PluginTurn]:
        yield PluginTurn()


@dataclass(frozen=True)
class Ingress:
    response: Response
    events: list[Event]


async def read_body(request: Request, limit: int) -> bytes:
    declared = request.headers.get("content-length")

    if declared is not None and declared.isdigit() and int(declared) > limit:
        raise PayloadTooLargeError(limit=limit)

    body = bytearray()

    async for chunk in request.stream():
        body.extend(chunk)

        if len(body) > limit:
            raise PayloadTooLargeError(limit=limit)

    return bytes(body)


class SkillProvider(Plugin, ABC):
    @abstractmethod
    async def skill_groups(self, db: AsyncSession, bot: Bot) -> Sequence[SkillGroup]: ...


class RouterHost(Plugin, ABC):
    @abstractmethod
    def collect_routers(self, plugins: Mapping[str, Plugin]) -> Sequence[APIRouter]: ...


class EventSource(Plugin, ABC):
    @abstractmethod
    async def receive(self, request: Request, db: AsyncSession) -> Ingress: ...


class IdentitySource(Plugin, ABC):
    @abstractmethod
    async def identify(self, request: Request) -> VerifiedIdentity | None: ...


class TurnSource(Plugin, ABC):
    show_instructions_to_editors: ClassVar[bool] = False
    internal: ClassVar[bool] = False

    @abstractmethod
    async def compose_turn(self, db: AsyncSession, event: Event, bot: Bot) -> TurnInput | None: ...

    @abstractmethod
    async def initiator(self, db: AsyncSession, event: Event) -> TurnInitiator | None: ...


class WorkflowAction(Plugin, ABC):
    action_label: ClassVar[str | None] = None
    title_label: ClassVar[str | None] = None
    target_hint: ClassVar[str]
    delivery_receipt: ClassVar[type[WorkflowReceiptMixin] | None] = None

    @abstractmethod
    async def accepts_target(self, events: EventSink, bot: Bot, target: str, title: str) -> bool: ...

    @abstractmethod
    async def plan_action(
        self, events: EventSink, bot: Bot, target: str, invocation: WorkflowInvocation, source: Event | None
    ) -> Event | None: ...


class WorkflowDestination(WorkflowAction, ABC):
    @override
    async def accepts_target(self, events: EventSink, bot: Bot, target: str, title: str) -> bool:
        request = await self.plan_delivery(
            events=events, bot=bot, target=target, text="Validate destination", source=None
        )
        return request is not None

    @override
    async def plan_action(
        self, events: EventSink, bot: Bot, target: str, invocation: WorkflowInvocation, source: Event | None
    ) -> Event | None:
        return await self.plan_delivery(
            events=events, bot=bot, target=target, text=invocation.text(), source=source
        )

    @abstractmethod
    async def plan_delivery(
        self, events: EventSink, bot: Bot, target: str, text: str, source: Event | None
    ) -> Event | None: ...


class WorkflowMaintainer(Plugin, ABC):
    @abstractmethod
    async def verify(self, events: EventSink, workflow_id: UUID) -> None: ...

    @abstractmethod
    async def forget(self, events: EventSink, workflow_id: UUID) -> None: ...


class Observer(Plugin, ABC):
    def offers_signal(self, event_type: str) -> bool:
        return False

    supports_external_delivery: ClassVar[bool] = False

    async def related_event(self, events: EventSink, event: Event, bot: Bot) -> Event | None:
        return None

    @abstractmethod
    async def can_observe(self, db: AsyncSession, bot: Bot, draft: SubscriptionCreate) -> str | None: ...


class ReplyChannel[Origin: Event](Plugin, ABC):
    reply_origin: type[Origin]
    reply_receipt: ClassVar[type[WorkflowReceiptMixin] | None] = None

    @abstractmethod
    def replies(self, context: HookContext) -> AbstractAsyncContextManager[ReplyProtocol[Origin]]: ...

    @override
    def bindings(self) -> list[Binding]:
        return [
            *super().bindings(),
            self._reply(name="post_reply", outcome=BotTurnCompleted),
            self._reply(name="apologise", outcome=BotTurnFailed),
            self._reply(name="refuse_access", outcome=BotTurnSkipped, reason=TurnSkipReason.ACCESS_DENIED),
            self._reply(
                name="mark_hop_limit",
                outcome=BotTurnSkipped,
                reason=TurnSkipReason.HOP_LIMIT,
                external_write=False,
            ),
        ]

    def answers(self, event: Event) -> bool:
        return (
            isinstance(event, BotTurnEvent)
            and event.origin_plugin == self.name
            and event.delivery is TurnDelivery.ORIGIN
        )

    def _reply(
        self,
        *,
        name: str,
        outcome: type[BotTurnEvent],
        reason: TurnSkipReason | None = None,
        external_write: bool = True,
    ) -> Binding:
        def answered(event: Event) -> bool:
            return self.answers(event=event) and (
                reason is None or (isinstance(event, BotTurnSkipped) and event.reason is reason)
            )

        return Binding(
            trigger=Trigger(event_type=outcome, when=answered),
            hook=Hook(name=f"{self.name}.{name}", run=self._deliver, external_write=external_write),
        )

    async def _deliver(self, event: Event, context: HookContext) -> None:
        if not isinstance(event, BotTurnEvent):
            raise HookDefinitionError(f"{event.type} isn't a turn outcome")

        origin = await context.store.get_event(db=context.db, event_id=event.origin_event_id)
        if not isinstance(origin, self.reply_origin):
            raise ReplyOriginError(origin_event_id=event.origin_event_id)

        async with self.replies(context=context) as replies:
            match event:
                case BotTurnCompleted():
                    await replies.post_reply(turn=event, origin=origin)
                case BotTurnFailed():
                    await replies.apologise(turn=event, origin=origin)
                case BotTurnSkipped(reason=TurnSkipReason.ACCESS_DENIED):
                    await replies.refuse_access(turn=event, origin=origin)
                case BotTurnSkipped(reason=TurnSkipReason.HOP_LIMIT):
                    await replies.mark_hop_limit(turn=event, origin=origin)


class SandboxPlugin(Plugin, ABC):
    workflow_code: WorkflowCodePolicy | None = None

    @abstractmethod
    def workflow_workspace(self) -> AbstractAsyncContextManager[SupportsCommands]: ...


class RuntimePlugin(Plugin, ABC):
    worker_harness: ClassVar[HarnessKind | None] = None

    @property
    def worker_tokens(self) -> tuple[SecretStr, ...]:
        return ()

    @abstractmethod
    def models(self) -> Sequence[ModelChoice]: ...

    @abstractmethod
    async def dispatch(self, turn: HarnessTurn) -> HarnessResult: ...

    async def drain(self) -> None:
        return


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
