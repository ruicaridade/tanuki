from typing import override
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.subscription import (
    SubscriptionNotFoundError,
    SubscriptionRefusedError,
    SubscriptionTypeError,
)
from tanuki.lib.engine.events import EventSink
from tanuki.models.bot import Bot
from tanuki.models.subscription import Subscription
from tanuki.plugin.replies import ReplyChannel
from tanuki.proto import SubscriptionCatalogProtocol, SubscriptionManageProtocol
from tanuki.queries import subscription as subscriptions
from tanuki.schema.events.bot import BotSubscriptionCreated, BotSubscriptionDeleted, TurnDelivery
from tanuki.schema.subscription import SubscriptionCreate, SubscriptionOrigin


class SubscriptionService(SubscriptionManageProtocol):
    def __init__(self, db: AsyncSession, events: EventSink, catalog: SubscriptionCatalogProtocol) -> None:
        self.db = db
        self.events = events
        self.catalog = catalog

    @override
    async def subscribe(
        self,
        bot: Bot,
        draft: SubscriptionCreate,
        created_by: str,
        created_by_user_id: UUID | None,
        origin: SubscriptionOrigin = SubscriptionOrigin.USER,
    ) -> Subscription:
        await self._validate(bot=bot, draft=draft)

        return await self.create_managed_subscription(
            bot=bot, draft=draft, created_by=created_by, created_by_user_id=created_by_user_id, origin=origin
        )

    @override
    async def ensure_subscription(
        self,
        bot: Bot,
        draft: SubscriptionCreate,
        created_by: str,
        created_by_user_id: UUID | None,
        origin: SubscriptionOrigin = SubscriptionOrigin.USER,
    ) -> None:
        if await subscriptions.exists_matching_subscription(
            db=self.db, bot_id=bot.id, event_type=draft.event_type, event_filter=draft.filter
        ):
            return

        await self.create_managed_subscription(
            bot=bot, draft=draft, created_by=created_by, created_by_user_id=created_by_user_id, origin=origin
        )

    @override
    async def list_subscriptions(self, bot: Bot) -> list[Subscription]:
        found = await subscriptions.list_bot_subscriptions(db=self.db, bot_id=bot.id)
        available = {item.event_type for item in self.catalog.subscribable_types()}
        return [subscription for subscription in found if subscription.event_type in available]

    @override
    async def unsubscribe(
        self, bot: Bot, subscription_id: UUID, deleted_by: str, deleted_by_user_id: UUID | None
    ) -> None:
        subscription = await subscriptions.find_subscription(db=self.db, subscription_id=subscription_id)

        if subscription is None or subscription.bot_id != bot.id:
            raise SubscriptionNotFoundError(subscription_id=subscription_id)

        if subscription.origin == SubscriptionOrigin.SYSTEM:
            raise SubscriptionRefusedError(reason="System rules are read-only.")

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
        return frozenset(
            item.plugin for item in self.catalog.subscribable_types() if item.event_type in event_types
        )

    @override
    async def create_managed_subscription(
        self,
        bot: Bot,
        draft: SubscriptionCreate,
        created_by: str,
        created_by_user_id: UUID | None,
        origin: SubscriptionOrigin = SubscriptionOrigin.USER,
    ) -> Subscription:
        created = await subscriptions.create_subscription(
            db=self.db,
            bot_id=bot.id,
            event_type=draft.event_type,
            event_filter=draft.filter,
            instruction=draft.instruction,
            origin=origin,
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
        if (
            observer is not None
            and not isinstance(observer, ReplyChannel)
            and draft.delivery is TurnDelivery.ORIGIN
        ):
            raise SubscriptionRefusedError(reason="this event has no reply destination, set delivery to none")

        refusal = None if observer is None else await observer.can_observe(db=self.db, bot=bot, draft=draft)

        if observer is None or refusal is not None:
            raise SubscriptionRefusedError(
                reason=refusal or "nothing can confirm that you can see these events"
            )
