from base64 import b64encode
from collections import defaultdict
from typing import override
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.subscription import SubscriptionNotFoundError
from tanuki.lib.avatars import compose_avatar
from tanuki.lib.events import EventSink
from tanuki.lib.memory import PUBLIC_MEMORY_ACTOR, private_memory_actor
from tanuki.lib.model_catalog import ModelCatalog
from tanuki.lib.registry import PluginRegistry
from tanuki.models.bot import Bot
from tanuki.models.subscription import Subscription
from tanuki.models.user import User
from tanuki.plugins.dashboard import queries
from tanuki.plugins.dashboard.errors import InvalidWorkflowError
from tanuki.plugins.dashboard.events import WorkflowSaved
from tanuki.plugins.dashboard.models import WorkflowLayout
from tanuki.plugins.dashboard.proto import DashboardProtocol
from tanuki.plugins.dashboard.schema import (
    DashboardBot,
    EventListItem,
    ModelOption,
    NotificationListItem,
    TriggerOption,
    TurnListItem,
    WorkflowCreate,
    WorkflowDetail,
    WorkflowMetadata,
    WorkspaceDetail,
)
from tanuki.proto import BotAccessProtocol, BotRegistryProtocol, IdentityProtocol, SubscriptionManageProtocol
from tanuki.schema.access import BotAccessLevel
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
from tanuki.schema.subscription import SubscriptionDetail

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
                requires_connection=item.plugin in registry.integrations,
            )
            for item in registry.subscribable_types()
            if (observer := registry.observer(event_type=item.event_type)) is not None
        ]
        return WorkspaceDetail(
            user=self.identities.detail(user=user),
            bots=bots,
            plugins=sorted(registry.plugins),
            tools=sorted(registry.bot_tools),
            models=[ModelOption(id=entry.model_id, name=entry.choice.name) for entry in self.models.listed()],
            default_model=self.models.default_model_id,
            triggers=triggers,
        )

    @override
    async def workflows(self, user: User) -> list[WorkflowDetail]:
        identifiers = [bot.id for bot, level in await self._visible(user=user) if level != BotAccessLevel.USE]
        rows = await queries.list_workflows(db=self.db, bot_ids=identifiers)
        return [_workflow(subscription=subscription, layout=layout) for subscription, layout in rows]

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

        subscription = None
        if draft.replaces:
            previous = await queries.find_subscription_for_update(db=self.db, subscription_id=draft.replaces)
            if previous is None or previous.bot_id != bot.id:
                raise SubscriptionNotFoundError(subscription_id=draft.replaces)
            if (
                previous.event_type == requested.event_type
                and previous.filter == requested.filter
                and previous.instruction == requested.instruction
                and previous.delivery == requested.delivery
                and previous.expires_at == requested.expires_at
            ):
                subscription = previous
                await queries.delete_layout(db=self.db, subscription_id=previous.id)
            else:
                await self.subscriptions.unsubscribe(
                    bot=bot, subscription_id=previous.id, deleted_by=user.actor_id, deleted_by_user_id=user.id
                )

        if subscription is None:
            subscription = await self.subscriptions.subscribe(
                bot=bot, draft=requested, created_by=user.actor_id, created_by_user_id=user.id
            )

        await queries.create_layout(db=self.db, subscription=subscription, layout=draft)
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
            actor_ids=[PUBLIC_MEMORY_ACTOR, private_memory_actor("api", user.actor_id)],
            user_id=user.id,
            before=before,
            limit=PAGE_SIZE,
        )
        return [
            EventListItem(id=identifier, bot_id=UUID(owner), type=kind, occurred_at=at, correlation_id=chain)
            for identifier, owner, kind, at, chain in rows
        ]

    @override
    async def turns(
        self, user: User, bot_id: UUID | None, before: UUID | None, conversation: str | None
    ) -> list[TurnListItem]:
        identifiers = await self._identifiers(user=user, bot_id=bot_id)
        rows = await queries.list_turns(
            db=self.db,
            bot_ids=identifiers,
            actor_ids=[PUBLIC_MEMORY_ACTOR, private_memory_actor("api", user.actor_id)],
            user_id=user.id,
            before=before,
            limit=PAGE_SIZE,
            conversation=conversation,
        )
        turns: list[TurnListItem] = []
        for record, result, text in rows:
            request = BotTurnRequested.model_validate(record.payload)
            outcome = (
                None
                if result is None
                else self.sink.store.catalog.parse(event_type=result.type, payload=result.payload)
            )
            reply = None
            if isinstance(outcome, BotTurnCompleted):
                reply = outcome.text
            elif isinstance(outcome, (BotTurnFailed, BotTurnSkipped)):
                reply = outcome.reason
            turns.append(
                TurnListItem(
                    id=request.id,
                    bot_id=request.bot_id,
                    conversation=request.conversation_key,
                    source=request.origin_plugin or "api",
                    occurred_at=request.occurred_at,
                    completed_at=outcome.occurred_at if outcome else None,
                    outcome=outcome.type if outcome else None,
                    prompt=text or request.instruction or "New event",
                    reply=reply,
                    usage=outcome.usage if isinstance(outcome, BotTurnCompleted) else None,
                    correlation_id=request.chain_id,
                    origin_id=request.origin_event_id,
                    subscription_id=request.subscription_id,
                )
            )
        return turns
