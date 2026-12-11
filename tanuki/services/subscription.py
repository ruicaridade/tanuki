from collections.abc import Sequence
from typing import override
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.subscription import (
    SubscriptionNotFoundError,
    SubscriptionRefusedError,
    SubscriptionTypeError,
)
from tanuki.lib.clock import utc_now
from tanuki.lib.events import EventSink
from tanuki.lib.queue import MATCHES, match_partition
from tanuki.models.bot import Bot
from tanuki.models.subscription import Subscription
from tanuki.proto import SubscriptionCatalogProtocol, SubscriptionManageProtocol
from tanuki.queries import event as events
from tanuki.queries import subscription as subscriptions
from tanuki.schema.events.base import Conversational, Event
from tanuki.schema.events.bot import BotSubscriptionCreated, BotSubscriptionDeleted, BotTurnRequested
from tanuki.schema.subscription import SubscriptionCondition, SubscriptionCreate, SubscriptionOperator

MISSING = object()


class SubscriptionMatcher:
    def __init__(self, db: AsyncSession) -> None:
        self.db = db

    async def match_event(self, event: Conversational) -> list[Subscription]:
        candidates = await subscriptions.list_active_subscriptions(
            db=self.db, event_type=event.type, now=utc_now()
        )
        eligible = [
            subscription
            for subscription in candidates
            if subscription.bot_id != event.author_bot_id
            and all(_holds(condition=condition, event=event) for condition in subscription.filter.conditions)
        ]
        participants = await self._participants(
            bot_ids={subscription.bot_id for subscription in eligible if subscription.filter.in_conversation},
            conversation_key=event.conversation_key,
        )
        matched: dict[UUID, Subscription] = {}
        for subscription in eligible:
            if not subscription.filter.in_conversation or subscription.bot_id in participants:
                matched.setdefault(subscription.bot_id, subscription)

        return list(matched.values())

    async def _participants(self, bot_ids: set[UUID], conversation_key: str) -> set[UUID]:
        if not bot_ids:
            return set()

        partitions = {
            match_partition(bot_id=bot_id, conversation_key=conversation_key): bot_id for bot_id in bot_ids
        }
        pending = await events.list_pending_partitions(db=self.db, queue=MATCHES, partitions=list(partitions))
        participants = {partitions[key] for key in pending}
        remaining = bot_ids - participants
        if remaining:
            known = await events.list_conversation_bots(
                db=self.db,
                event_type=BotTurnRequested.type,
                bot_ids=list(remaining),
                conversation_key=conversation_key,
            )
            participants.update(UUID(identifier) for identifier in known)

        return participants


class SubscriptionService(SubscriptionManageProtocol):
    def __init__(self, db: AsyncSession, events: EventSink, catalog: SubscriptionCatalogProtocol) -> None:
        self.db = db
        self.events = events
        self.catalog = catalog

    @override
    async def subscribe(
        self, bot: Bot, draft: SubscriptionCreate, created_by: str, created_by_user_id: UUID | None
    ) -> Subscription:
        await self._validate(bot=bot, draft=draft)

        return await self._create(
            bot=bot, draft=draft, created_by=created_by, created_by_user_id=created_by_user_id
        )

    @override
    async def ensure_subscription(
        self, bot: Bot, draft: SubscriptionCreate, created_by: str, created_by_user_id: UUID | None
    ) -> None:
        if await subscriptions.exists_matching_subscription(
            db=self.db, bot_id=bot.id, event_type=draft.event_type, event_filter=draft.filter
        ):
            return

        await self._create(bot=bot, draft=draft, created_by=created_by, created_by_user_id=created_by_user_id)

    @override
    async def list_subscriptions(self, bot: Bot) -> list[Subscription]:
        return list(await subscriptions.list_bot_subscriptions(db=self.db, bot_id=bot.id))

    @override
    async def unsubscribe(
        self, bot: Bot, subscription_id: UUID, deleted_by: str, deleted_by_user_id: UUID | None
    ) -> None:
        subscription = await subscriptions.find_subscription(db=self.db, subscription_id=subscription_id)

        if subscription is None or subscription.bot_id != bot.id:
            raise SubscriptionNotFoundError(subscription_id=subscription_id)

        event_type = subscription.event_type
        await subscriptions.delete_subscription(db=self.db, subscription=subscription)
        await self.events.emit(
            event=BotSubscriptionDeleted(
                bot_id=bot.id,
                subscription_id=subscription_id,
                event_type=event_type,
                deleted_by=deleted_by,
                deleted_by_user_id=deleted_by_user_id,
            ),
        )

    @override
    async def connected_plugins(self, bot: Bot) -> frozenset[str]:
        event_types = await subscriptions.list_bot_event_types(db=self.db, bot_id=bot.id)
        owners = (self.catalog.owner(event_type=event_type) for event_type in event_types)
        return frozenset(owner for owner in owners if owner is not None)

    async def _create(
        self, bot: Bot, draft: SubscriptionCreate, created_by: str, created_by_user_id: UUID | None
    ) -> Subscription:
        created = await subscriptions.create_subscription(
            db=self.db,
            bot_id=bot.id,
            event_type=draft.event_type,
            event_filter=draft.filter,
            instruction=draft.instruction,
            delivery=draft.delivery,
            created_by=created_by,
            created_by_user_id=created_by_user_id,
            expires_at=draft.expires_at,
        )
        await self.events.emit(
            event=BotSubscriptionCreated(
                bot_id=bot.id,
                subscription_id=created.id,
                event_type=created.event_type,
                created_by=created_by,
                created_by_user_id=created_by_user_id,
            ),
        )
        return created

    async def _validate(self, bot: Bot, draft: SubscriptionCreate) -> None:
        known = {item.event_type: item for item in self.catalog.subscribable_types()}
        item = known.get(draft.event_type)

        if item is None:
            raise SubscriptionTypeError(event_type=draft.event_type, known=sorted(known))

        unknown = [
            condition.field for condition in draft.filter.conditions if condition.field not in item.fields
        ]

        if unknown:
            raise SubscriptionRefusedError(reason=f"unknown fields {unknown}; use any of {item.fields}")

        observer = self.catalog.observer(event_type=draft.event_type)
        refusal = (
            None
            if observer is None
            else await observer.can_observe(db=self.db, bot=bot, event_filter=draft.filter)
        )

        if observer is None or refusal is not None:
            raise SubscriptionRefusedError(
                reason=refusal or "nothing can confirm that you can see these events"
            )


def _holds(condition: SubscriptionCondition, event: Event) -> bool:
    actual = getattr(event, condition.field, MISSING)

    if actual is MISSING:
        return False

    match condition.operator:
        case SubscriptionOperator.EQUALS:
            return actual == condition.value
        case SubscriptionOperator.NOT_EQUALS:
            return actual != condition.value
        case SubscriptionOperator.CONTAINS:
            return isinstance(actual, Sequence) and not isinstance(actual, str) and condition.value in actual
