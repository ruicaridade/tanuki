from base64 import b64encode
from collections import defaultdict
from datetime import timedelta
from typing import override
from uuid import UUID, uuid7

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.subscription import SubscriptionNotFoundError, SubscriptionRefusedError
from tanuki.lib.avatars import compose_avatar
from tanuki.lib.clock import utc_now
from tanuki.lib.events import EventSink
from tanuki.lib.model_catalog import ModelCatalog
from tanuki.lib.plugin import WorkflowAction
from tanuki.lib.registry import PluginRegistry
from tanuki.models.bot import Bot
from tanuki.models.subscription import Subscription
from tanuki.models.user import User
from tanuki.plugins.dashboard import queries
from tanuki.plugins.dashboard import triggers as signals
from tanuki.plugins.dashboard.errors import InvalidWorkflowError, WorkflowDestinationError
from tanuki.plugins.dashboard.events import (
    DraftDeleted,
    NotificationDelivered,
    StepBlocked,
    StepCompleted,
    StepReady,
    WorkflowSaved,
)
from tanuki.plugins.dashboard.models import WorkflowLayout
from tanuki.plugins.dashboard.proto import DashboardProtocol
from tanuki.plugins.dashboard.schema import (
    DashboardBot,
    EventListItem,
    ModelOption,
    NotificationListItem,
    OutputStep,
    TriggerOption,
    TurnListItem,
    TurnScope,
    UsageDetail,
    UsageListItem,
    WorkflowActionOption,
    WorkflowCreate,
    WorkflowDetail,
    WorkflowGraph,
    WorkflowMetadata,
    WorkspaceDetail,
)
from tanuki.proto import BotAccessProtocol, BotRegistryProtocol, IdentityProtocol, SubscriptionManageProtocol
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.events.base import Conversational
from tanuki.schema.events.bot import (
    BotAccessGranted,
    BotAccessRevoked,
    BotAvatarChanged,
    BotConnectionAssigned,
    BotConnectionUnassigned,
    BotCreated,
    BotSkillDeleted,
    BotSkillUpdated,
    BotSubscriptionCreated,
    BotSubscriptionDeleted,
    BotTurnCompleted,
    BotTurnFailed,
    BotTurnRequested,
    BotTurnSkipped,
    BotUpdated,
    TurnDelivery,
)
from tanuki.schema.subscription import (
    SubscriptionCondition,
    SubscriptionCreate,
    SubscriptionDetail,
    SubscriptionFilter,
    SubscriptionOperator,
    SubscriptionOrigin,
)

PAGE_SIZE = 40
CHANGES = (
    BotCreated,
    BotUpdated,
    BotAvatarChanged,
    BotAccessGranted,
    BotAccessRevoked,
    BotConnectionAssigned,
    BotConnectionUnassigned,
    BotSubscriptionCreated,
    BotSubscriptionDeleted,
    BotSkillUpdated,
    BotSkillDeleted,
    WorkflowSaved,
    DraftDeleted,
    StepBlocked,
    StepCompleted,
    NotificationDelivered,
    BotTurnRequested,
    BotTurnCompleted,
    BotTurnFailed,
    BotTurnSkipped,
)


def _workflow(subscription: Subscription, layout: WorkflowLayout | None) -> WorkflowDetail:
    return WorkflowDetail(
        bot_id=subscription.bot_id,
        subscription=SubscriptionDetail.model_validate(subscription),
        layout=WorkflowMetadata.model_validate(layout, from_attributes=True) if layout else None,
    )


class DashboardService(DashboardProtocol):
    def __init__(
        self,
        *,
        db: AsyncSession,
        models: ModelCatalog,
        plugins: PluginRegistry,
        sink: EventSink,
        bots: BotRegistryProtocol,
        access: BotAccessProtocol,
        identities: IdentityProtocol,
        subscriptions: SubscriptionManageProtocol,
    ) -> None:
        self.db = db
        self.models = models
        self.plugins = plugins
        self.sink = sink
        self.bots = bots
        self.access = access
        self.identities = identities
        self.subscriptions = subscriptions

    async def _visible(self, user: User) -> list[tuple[Bot, BotAccessLevel]]:
        bots = await self.bots.list_bots()
        levels = await self.access.levels(bots=bots, user_id=user.id)
        return [(bot, levels[bot.id]) for bot in bots if bot.id in levels]

    @override
    async def workspace(self, user: User) -> WorkspaceDetail:
        visible = await self._visible(user=user)
        registry = self.plugins
        connections: defaultdict[UUID, list[str]] = defaultdict(list)
        for identifier, plugin in await queries.list_connections(
            db=self.db, bot_ids=[bot.id for bot, _ in visible]
        ):
            if plugin in registry.integrations:
                connections[identifier].append(plugin)
        bots = [
            DashboardBot(
                id=bot.id,
                level=level,
                builtin=bot.builtin,
                name=bot.name,
                display_name=bot.display_name,
                description=bot.description,
                model_id=bot.model_id,
                tools=bot.tools,
                config=bot.config,
                avatar=bot.avatar,
                portrait=b64encode(compose_avatar(avatar=bot.avatar).encode()).decode(),
                connections=connections[bot.id],
            )
            for bot, level in visible
        ]
        triggers = [
            TriggerOption(
                event_type=item.event_type,
                plugin=item.plugin,
                fields=item.fields,
                reply=observer.supports_origin_delivery,
                reply_result=observer.reply_receipt is not None,
                external_delivery=observer.supports_external_delivery,
                requires_connection=item.plugin in registry.integrations,
            )
            for item in registry.subscribable_types()
            if (observer := registry.observer(event_type=item.event_type)) is not None
        ]
        admin = self.identities.is_admin(user=user)
        triggers.extend(
            signal
            for kind in registry.events.types.values()
            if (signal := signals.option(registry=registry, kind=kind, admin=admin)) is not None
        )
        return WorkspaceDetail(
            user=self.identities.detail(user=user),
            bots=bots,
            plugins=sorted(registry.plugins),
            tools=sorted(registry.bot_tools),
            models=[ModelOption(id=entry.model_id, name=entry.choice.name) for entry in self.models.listed()],
            default_model=self.models.default_model_id,
            triggers=triggers,
            workflow_code=registry.sandbox.workflow_code if admin and registry.sandbox else None,
            actions={
                name: WorkflowActionOption(
                    label=plugin.action_label,
                    title_label=plugin.title_label,
                    requires_connection=name in registry.integrations,
                    returns_result=plugin.delivery_receipt is not None,
                )
                for name, plugin in registry.plugins.items()
                if isinstance(plugin, WorkflowAction)
            },
            destinations={
                name: plugin.target_hint
                for name, plugin in registry.plugins.items()
                if isinstance(plugin, WorkflowAction)
            },
        )

    @override
    async def workflows(self, user: User) -> list[WorkflowDetail]:
        identifiers = [bot.id for bot, level in await self._visible(user=user) if level != BotAccessLevel.USE]
        rows = await queries.list_workflows(db=self.db, bot_ids=identifiers)
        drafts = await queries.list_drafts(db=self.db, bot_ids=identifiers)
        return [
            WorkflowDetail(
                draft=True,
                bot_id=item.bot_id,
                subscription=item.draft,
                layout=WorkflowMetadata.model_validate(item, from_attributes=True),
            )
            for item in drafts
            if item.draft and item.graph and all(step.bot_id in identifiers for step in item.graph.agents)
        ] + [
            _workflow(subscription=subscription, layout=layout)
            for subscription, layout in rows
            if not layout
            or not layout.graph
            or all(agent.bot_id in identifiers for agent in layout.graph.agents)
        ]

    async def _agents(
        self, bot: Bot, user: User, draft: WorkflowCreate, graph: WorkflowGraph, signal: TriggerOption | None
    ) -> dict[UUID, Bot]:
        primary = graph.roots[0]
        requested = draft.subscription
        scheduled = self.plugins.owner(event_type=requested.event_type) == "schedules"
        replies = [step for step in graph.outputs if step.delivery == "origin"]
        if (
            primary.bot_id != bot.id
            or primary.instruction != requested.instruction
            or draft.destination is not None
            or bool(replies) != (requested.delivery == TurnDelivery.ORIGIN)
            or len(replies) > 1
            or any(step.inputs != (primary.id,) for step in replies)
            or (
                not signal
                and not scheduled
                and (len(graph.roots) > 1 or any(step.delivery == "notification" for step in graph.outputs))
            )
        ):
            raise InvalidWorkflowError()

        allowed = {
            item.id: item for item, level in await self._visible(user=user) if level != BotAccessLevel.USE
        }
        if any(step.bot_id not in allowed for step in graph.agents):
            raise InvalidWorkflowError()
        if signal and not signals.valid(option=signal, draft=requested, bots=set(allowed)):
            raise InvalidWorkflowError()
        observer = self.plugins.observer(event_type=requested.event_type)
        if (
            replies
            and graph.children(step_id=replies[0].id)
            and (not observer or observer.reply_receipt is None)
        ):
            raise InvalidWorkflowError()
        if graph.code_steps and (
            not self.identities.is_admin(user=user)
            or not self.plugins.sandbox
            or any(step.policy != self.plugins.sandbox.workflow_code for step in graph.code_steps)
        ):
            raise InvalidWorkflowError()
        if graph.requires_owner:
            if signal or not observer or not observer.supports_external_delivery:
                raise InvalidWorkflowError()
            if not draft.draft:
                for identifier in {step.bot_id for step in graph.agents}:
                    await self.access.require(
                        bot=allowed[identifier], user_id=user.id, level=BotAccessLevel.OWNER
                    )
        await self._validate_outputs(bot=bot, draft=draft, graph=graph)
        return allowed

    async def _validate_outputs(self, bot: Bot, draft: WorkflowCreate, graph: WorkflowGraph) -> None:
        for position, output in enumerate(graph.steps, start=1):
            if not isinstance(output, OutputStep) or output.delivery != "plugin":
                continue
            plugin = self.plugins.plugins.get(output.plugin)
            if not isinstance(plugin, WorkflowAction) or (
                graph.children(step_id=output.id) and plugin.delivery_receipt is None
            ):
                raise WorkflowDestinationError(position=position)
            if not draft.draft and not await plugin.accepts_target(
                events=self.sink, bot=bot, target=output.target, title=output.title or draft.title
            ):
                raise WorkflowDestinationError(position=position, bot=bot.name)

    async def _register_steps(
        self, graph: WorkflowGraph, subscription: Subscription, agents: dict[UUID, Bot], signal: bool
    ) -> None:
        for step in graph.agents:
            if not signal and step == graph.roots[0]:
                continue
            condition = SubscriptionCondition(
                field="route", operator=SubscriptionOperator.EQUALS, value=f"{subscription.id}:{step.id}"
            )
            await self.subscriptions.ensure_subscription(
                bot=agents[step.bot_id],
                draft=SubscriptionCreate(
                    event_type=StepReady.type,
                    filter=SubscriptionFilter(conditions=[condition]),
                    instruction=step.instruction,
                    delivery=TurnDelivery.NONE,
                    expires_at=subscription.expires_at,
                ),
                origin=subscription.origin,
                created_by=subscription.created_by,
                created_by_user_id=subscription.created_by_user_id,
            )

    @override
    async def discard(self, bot: Bot, user: User, draft_id: UUID) -> None:
        item = await queries.find_layout(db=self.db, subscription_id=draft_id, lock=True)
        allowed = {entry.id for entry, level in await self._visible(user=user) if level != BotAccessLevel.USE}
        if (
            not item
            or not item.draft
            or item.bot_id != bot.id
            or not item.graph
            or any(step.bot_id not in allowed for step in item.graph.agents)
        ):
            raise SubscriptionNotFoundError(subscription_id=draft_id)
        await queries.delete_layout(db=self.db, subscription_id=draft_id)
        await self.sink.emit(event=DraftDeleted(bot_id=bot.id, draft_id=draft_id, user_id=user.id))

    async def _replace_draft(self, draft: WorkflowCreate, agents: dict[UUID, Bot]) -> bool:
        graph = draft.graph

        if draft.replaces:
            existing = await queries.find_layout(db=self.db, subscription_id=draft.replaces, lock=True)
            if existing and existing.draft:
                if (
                    not graph
                    or not existing.graph
                    or any(step.bot_id not in agents for step in existing.graph.agents)
                ):
                    raise InvalidWorkflowError()
                await queries.delete_layout(db=self.db, subscription_id=draft.replaces)
                return True

        return False

    async def _replace_subscription(
        self, draft: WorkflowCreate, agents: dict[UUID, Bot], bot: Bot, user: User
    ) -> tuple[Subscription | None, SubscriptionOrigin]:
        requested = draft.subscription
        graph = draft.graph
        if draft.replaces:
            previous = await queries.find_subscription_for_update(db=self.db, subscription_id=draft.replaces)
            if (
                previous is None
                or previous.event_type == StepReady.type
                or (previous.bot_id != bot.id and previous.bot_id not in agents)
            ):
                raise SubscriptionNotFoundError(subscription_id=draft.replaces)
            if previous.origin == SubscriptionOrigin.SYSTEM:
                raise SubscriptionRefusedError(reason="System rules are read-only.")

            layout = await queries.find_layout(db=self.db, subscription_id=previous.id)
            prior = layout.graph if layout else None
            if prior and (not graph or any(step.bot_id not in agents for step in prior.agents)):
                raise InvalidWorkflowError()
            unchanged = (prior is None and graph is None) or (
                prior is not None and graph is not None and prior.same_plan(other=graph)
            )
            if (
                unchanged
                and previous.bot_id == bot.id
                and previous.event_type == requested.event_type
                and previous.filter == requested.filter
                and previous.instruction == requested.instruction
                and previous.delivery == requested.delivery
                and previous.expires_at == requested.expires_at
            ):
                await queries.delete_layout(db=self.db, subscription_id=previous.id)
                return previous, previous.origin
            await self.subscriptions.unsubscribe(
                bot=agents.get(previous.bot_id, bot),
                subscription_id=previous.id,
                deleted_by=user.actor_id,
                deleted_by_user_id=user.id,
            )

            return None, previous.origin

        return None, SubscriptionOrigin.USER

    @override
    async def save(self, bot: Bot, user: User, draft: WorkflowCreate) -> WorkflowDetail:
        requested = draft.subscription
        if (
            requested.instruction is None
            or (
                draft.destination is not None
                and (
                    requested.delivery == TurnDelivery.ORIGIN
                    or self.plugins.owner(event_type=requested.event_type) != "schedules"
                )
            )
            or (requested.expires_at is not None and requested.expires_at.tzinfo is None)
        ):
            raise InvalidWorkflowError()

        graph = draft.graph
        kind = self.plugins.events.types.get(requested.event_type)
        signal = None
        if kind and not issubclass(kind, Conversational):
            signal = signals.option(
                registry=self.plugins, kind=kind, admin=self.identities.is_admin(user=user)
            )
            if not signal or not graph:
                raise InvalidWorkflowError()
        agents = (
            await self._agents(bot=bot, user=user, draft=draft, graph=graph, signal=signal) if graph else {}
        )
        if draft.draft and (not graph or not kind or requested.event_type == StepReady.type):
            raise InvalidWorkflowError()

        replacing_draft = await self._replace_draft(draft=draft, agents=agents)
        if draft.draft:
            if draft.replaces and not replacing_draft:
                raise InvalidWorkflowError()
            planned = SubscriptionDetail(
                id=draft.replaces or uuid7(),
                created_by=user.actor_id,
                created_at=utc_now(),
                **requested.model_dump(),
            )
            await queries.create_layout(db=self.db, bot_id=bot.id, subscription=planned, layout=draft)
            await self.sink.emit(
                event=WorkflowSaved(bot_id=bot.id, subscription_id=planned.id, user_id=user.id, draft=True)
            )
            return WorkflowDetail(draft=True, bot_id=bot.id, subscription=planned, layout=draft)

        subscription = None
        origin = SubscriptionOrigin.USER
        if not replacing_draft:
            subscription, origin = await self._replace_subscription(
                draft=draft, agents=agents, bot=bot, user=user
            )

        if subscription is None:
            create = (
                self.subscriptions.create_managed_subscription if signal else self.subscriptions.subscribe
            )
            subscription = await create(
                bot=bot, draft=requested, created_by=user.actor_id, created_by_user_id=user.id, origin=origin
            )

            if graph:
                await self._register_steps(
                    graph=graph, subscription=subscription, agents=agents, signal=signal is not None
                )

        await queries.create_layout(db=self.db, bot_id=bot.id, subscription=subscription, layout=draft)
        await self.sink.emit(
            event=WorkflowSaved(bot_id=bot.id, subscription_id=subscription.id, user_id=user.id)
        )
        return WorkflowDetail(
            bot_id=bot.id, subscription=SubscriptionDetail.model_validate(subscription), layout=draft
        )

    async def _identifiers(self, user: User, bot_id: UUID | None) -> list[str]:
        return [
            str(bot.id) for bot, _ in await self._visible(user=user) if bot_id is None or bot.id == bot_id
        ]

    @override
    async def notifications(self, user: User) -> list[NotificationListItem]:
        identifiers = await self._identifiers(user=user, bot_id=None)
        rows = await queries.list_notifications(
            db=self.db,
            bot_ids=identifiers,
            user_id=user.id,
            limit=PAGE_SIZE,
        )
        return [
            NotificationListItem(id=identifier, bot_id=bot_id, occurred_at=at, title=title, text=text)
            for identifier, bot_id, at, title, text in rows
            if title is not None
        ]

    @override
    async def events(self, user: User, bot_id: UUID | None, before: UUID | None) -> list[EventListItem]:
        identifiers = await self._identifiers(user=user, bot_id=bot_id)
        rows = await queries.list_events(
            db=self.db,
            bot_ids=identifiers,
            event_types=[event.type for event in CHANGES],
            before=before,
            limit=PAGE_SIZE,
        )
        return [
            EventListItem(id=identifier, bot_id=UUID(owner), type=kind, occurred_at=at, correlation_id=chain)
            for identifier, owner, kind, at, chain in rows
        ]

    async def _turn_scope(self, user: User, bot_id: UUID | None, days: int | None) -> TurnScope:
        visible = [
            (str(bot.id), level)
            for bot, level in await self._visible(user=user)
            if bot_id is None or bot.id == bot_id
        ]
        return TurnScope(
            since=utc_now() - timedelta(days=days) if days is not None else None,
            bot_ids=[identifier for identifier, _ in visible],
            editable=[identifier for identifier, level in visible if level != BotAccessLevel.USE],
        )

    @override
    async def usage(self, user: User, bot_id: UUID | None, days: int) -> UsageDetail:
        scope = await self._turn_scope(user=user, bot_id=bot_id, days=days)
        rows = await queries.list_usage(db=self.db, scope=scope)
        total, *bots = [UsageListItem.model_validate(row) for row in rows]
        return UsageDetail(total=total, bots=bots)

    @override
    async def turns(
        self, user: User, bot_id: UUID | None, before: UUID | None, days: int | None = None
    ) -> list[TurnListItem]:
        scope = await self._turn_scope(user=user, bot_id=bot_id, days=days)
        rows = await queries.list_turns(
            db=self.db,
            scope=scope,
            before=before,
            limit=PAGE_SIZE,
        )
        return [TurnListItem.model_validate(row) for row in rows]
