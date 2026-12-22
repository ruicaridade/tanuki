from collections.abc import Sequence
from datetime import datetime
from uuid import UUID

from sqlalchemy import exists, or_, select
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.models.subscription import Subscription
from tanuki.schema.conversation import Conversation
from tanuki.schema.events.bot import TurnDelivery
from tanuki.schema.subscription import SubscriptionFilter, SubscriptionOrigin


async def list_active_subscriptions(
    db: AsyncSession,
    event_type: str,
    now: datetime,
    subscription_ids: frozenset[UUID] | None = None,
    bot_id: UUID | None = None,
) -> Sequence[Subscription]:
    statement = (
        select(Subscription)
        .where(
            Subscription.event_type == event_type,
            or_(Subscription.expires_at.is_(None), Subscription.expires_at > now),
        )
        .order_by(Subscription.created_at, Subscription.id)
    )
    if bot_id is not None:
        statement = statement.where(Subscription.bot_id == bot_id)
    if subscription_ids is not None:
        statement = statement.where(Subscription.id.in_(subscription_ids))

    result = await db.execute(statement)
    return result.scalars().all()


async def list_bot_subscriptions(db: AsyncSession, bot_id: UUID) -> Sequence[Subscription]:
    result = await db.execute(
        select(Subscription)
        .where(Subscription.bot_id == bot_id)
        .order_by(Subscription.created_at, Subscription.id)
    )
    return result.scalars().all()


async def list_bot_event_types(db: AsyncSession, bot_id: UUID) -> Sequence[str]:
    result = await db.execute(select(Subscription.event_type).where(Subscription.bot_id == bot_id).distinct())
    return result.scalars().all()


async def find_subscription(db: AsyncSession, subscription_id: UUID) -> Subscription | None:
    return await db.get(Subscription, subscription_id)


async def exists_matching_subscription(
    db: AsyncSession, bot_id: UUID, event_type: str, event_filter: SubscriptionFilter
) -> bool:
    result = await db.execute(
        select(
            exists().where(
                Subscription.bot_id == bot_id,
                Subscription.event_type == event_type,
                Subscription.filter == event_filter,
            ),
        ),
    )
    return result.scalar_one()


async def create_subscription(
    db: AsyncSession,
    *,
    bot_id: UUID,
    event_type: str,
    event_filter: SubscriptionFilter,
    instruction: str | None,
    delivery: TurnDelivery,
    created_by: str,
    created_by_user_id: UUID | None,
    expires_at: datetime | None,
    origin: SubscriptionOrigin = SubscriptionOrigin.USER,
) -> Subscription:
    subscription = Subscription(
        bot_id=bot_id,
        event_type=event_type,
        filter=event_filter,
        instruction=instruction,
        delivery=delivery,
        origin=origin,
        created_by=created_by,
        created_by_user_id=created_by_user_id,
        expires_at=expires_at,
    )
    db.add(subscription)
    await db.flush()
    await db.refresh(subscription)
    return subscription


async def delete_subscription(db: AsyncSession, subscription: Subscription) -> None:
    await db.delete(subscription)
    await db.flush()


async def update_subscription_home(db: AsyncSession, subscription: Subscription, home: Conversation) -> None:
    subscription.home = home
    await db.flush()
