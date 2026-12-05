from collections.abc import Sequence
from datetime import datetime
from uuid import UUID

from sqlalchemy import and_, exists, func, or_, select
from sqlalchemy.dialects.postgresql import insert
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import aliased, joinedload

from tanuki.models.event import Delivery, EventRecord
from tanuki.models.slack import SlackApp
from tanuki.schema.delivery import DeliveryReason, DeliveryStatus
from tanuki.schema.events.base import Event

FINISHED_STATUSES = (DeliveryStatus.ANSWERED, DeliveryStatus.SILENT)


async def create_event(db: AsyncSession, *, key: str, payload: Event) -> None:
    statement = (
        insert(EventRecord)
        .values(type=payload.type, key=key, payload=payload)
        .on_conflict_do_nothing(index_elements=["key"])
    )
    await db.execute(statement)


async def get_event_for_key(db: AsyncSession, key: str) -> EventRecord:
    result = await db.execute(select(EventRecord).where(EventRecord.key == key))
    return result.scalar_one()


async def create_delivery(
    db: AsyncSession,
    *,
    event: EventRecord,
    bot_id: UUID,
    slack_app_id: UUID,
    reason: DeliveryReason,
    conversation_key: str,
    actor_id: str,
    from_bot: bool,
) -> None:
    statement = (
        insert(Delivery)
        .values(
            event_id=event.id,
            bot_id=bot_id,
            slack_app_id=slack_app_id,
            reason=reason,
            status=DeliveryStatus.PENDING,
            conversation_key=conversation_key,
            actor_id=actor_id,
            from_bot=from_bot,
        )
        .on_conflict_do_nothing(index_elements=["event_id", "bot_id"])
    )
    await db.execute(statement)


async def exists_conversation_delivery(db: AsyncSession, bot_id: UUID, conversation_key: str) -> bool:
    result = await db.execute(
        select(
            exists().where(Delivery.bot_id == bot_id, Delivery.conversation_key == conversation_key),
        ),
    )
    return result.scalar_one()


async def list_finished_actor_deliveries(
    db: AsyncSession, bot_id: UUID, conversation_key: str, actor_id: str, limit: int
) -> Sequence[Delivery]:
    result = await db.execute(
        select(Delivery)
        .options(joinedload(Delivery.event))
        .where(
            Delivery.bot_id == bot_id,
            Delivery.conversation_key == conversation_key,
            Delivery.actor_id == actor_id,
            Delivery.status.in_(FINISHED_STATUSES),
        )
        .order_by(Delivery.created_at.desc())
        .limit(limit),
    )
    return result.scalars().all()


async def list_bot_authored_deliveries(
    db: AsyncSession, conversation_key: str, limit: int
) -> Sequence[Delivery]:
    result = await db.execute(
        select(Delivery)
        .where(Delivery.conversation_key == conversation_key, Delivery.from_bot.is_(True))
        .limit(limit),
    )
    return result.scalars().all()


async def list_claimable_deliveries(
    db: AsyncSession, now: datetime, bot_limit: int, limit: int
) -> Sequence[Delivery]:
    running = aliased(Delivery)
    active = and_(running.status == DeliveryStatus.RUNNING, running.lease_expires_at > now)
    thread_busy = (
        exists()
        .where(
            active, running.bot_id == Delivery.bot_id, running.conversation_key == Delivery.conversation_key
        )
        .correlate(Delivery)
    )
    bot_load = (
        select(func.count())
        .where(active, running.bot_id == Delivery.bot_id)
        .correlate(Delivery)
        .scalar_subquery()
    )
    claimable = or_(
        and_(Delivery.status == DeliveryStatus.PENDING, Delivery.available_at <= now),
        and_(Delivery.status == DeliveryStatus.RUNNING, Delivery.lease_expires_at <= now),
    )
    result = await db.execute(
        select(Delivery)
        .where(claimable, ~thread_busy, bot_load < bot_limit)
        .order_by(Delivery.created_at)
        .limit(limit)
        .with_for_update(skip_locked=True, of=Delivery),
    )
    return result.scalars().all()


async def get_delivery(db: AsyncSession, delivery_id: UUID) -> Delivery:
    result = await db.execute(
        select(Delivery)
        .where(Delivery.id == delivery_id)
        .options(
            joinedload(Delivery.event),
            joinedload(Delivery.bot),
            joinedload(Delivery.slack_app).joinedload(SlackApp.workspace),
            joinedload(Delivery.slack_app).joinedload(SlackApp.bot),
        ),
    )
    return result.scalar_one()


async def update_delivery_claim(
    db: AsyncSession, *, delivery: Delivery, lease_expires_at: datetime, attempts: int
) -> Delivery:
    delivery.status = DeliveryStatus.RUNNING
    delivery.lease_expires_at = lease_expires_at
    delivery.attempts = attempts
    await db.flush()
    return delivery


async def update_delivery_retry(
    db: AsyncSession, *, delivery: Delivery, available_at: datetime, failure_reason: str
) -> Delivery:
    delivery.status = DeliveryStatus.PENDING
    delivery.available_at = available_at
    delivery.lease_expires_at = None
    delivery.failure_reason = failure_reason
    await db.flush()
    return delivery


async def update_delivery_result(
    db: AsyncSession,
    *,
    delivery: Delivery,
    status: DeliveryStatus,
    reply_ts: str | None,
    failure_reason: str | None,
) -> Delivery:
    delivery.status = status
    delivery.reply_ts = reply_ts
    delivery.failure_reason = failure_reason
    delivery.lease_expires_at = None
    await db.flush()
    return delivery
