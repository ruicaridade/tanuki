from collections.abc import Sequence
from datetime import datetime
from uuid import UUID

from sqlalchemy import ColumnElement, String, and_, cast, delete, or_, select
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import aliased

from tanuki.models.connection import BotConnection
from tanuki.models.event import EventRecord
from tanuki.models.subscription import Subscription
from tanuki.plugins.dashboard.models import WorkflowLayout
from tanuki.plugins.dashboard.schema import WorkflowMetadata
from tanuki.schema.events.bot import TURN_OUTCOMES, BotSubscriptionCreated, BotTurnCompleted, BotTurnRequested


async def list_connections(db: AsyncSession, bot_ids: Sequence[UUID]) -> Sequence[tuple[UUID, str]]:
    result = await db.execute(
        select(BotConnection.bot_id, BotConnection.plugin)
        .where(BotConnection.bot_id.in_(bot_ids))
        .order_by(BotConnection.bot_id, BotConnection.plugin)
    )
    return result.tuples().all()


async def list_workflows(
    db: AsyncSession, bot_ids: Sequence[UUID]
) -> Sequence[tuple[Subscription, WorkflowLayout | None]]:
    result = await db.execute(
        select(Subscription, WorkflowLayout)
        .outerjoin(WorkflowLayout, WorkflowLayout.subscription_id == Subscription.id)
        .where(Subscription.bot_id.in_(bot_ids))
        .order_by(Subscription.created_at.desc(), Subscription.id.desc())
    )
    return result.tuples().all()


async def find_subscription_for_update(db: AsyncSession, subscription_id: UUID) -> Subscription | None:
    result = await db.execute(
        select(Subscription).where(Subscription.id == subscription_id).with_for_update()
    )
    return result.scalar_one_or_none()


async def create_layout(db: AsyncSession, subscription: Subscription, layout: WorkflowMetadata) -> None:
    db.add(
        WorkflowLayout(
            subscription_id=subscription.id,
            bot_id=subscription.bot_id,
            title=layout.title,
            positions=layout.positions,
            destination=layout.destination,
        )
    )
    await db.flush()


async def delete_layout(db: AsyncSession, subscription_id: UUID) -> None:
    await db.execute(delete(WorkflowLayout).where(WorkflowLayout.subscription_id == subscription_id))
    await db.flush()


async def delete_bot_layouts(db: AsyncSession, bot_id: UUID) -> None:
    await db.execute(delete(WorkflowLayout).where(WorkflowLayout.bot_id == bot_id))
    await db.flush()


def _visible_turn(actor_ids: Sequence[str], user_id: UUID) -> ColumnElement[bool]:
    creation = aliased(EventRecord)
    scheduled = EventRecord.payload["origin_plugin"].astext == "schedules"
    owned_schedule = and_(
        scheduled,
        or_(
            EventRecord.payload["subscription_id"].astext.in_(
                select(cast(Subscription.id, String))
                .where(Subscription.created_by_user_id == user_id)
                .correlate(None)
            ),
            EventRecord.payload["subscription_id"].astext.in_(
                select(creation.payload["subscription_id"].astext).where(
                    creation.type == BotSubscriptionCreated.type,
                    creation.payload["created_by_user_id"].astext == str(user_id),
                )
            ),
        ),
    )
    return and_(
        EventRecord.type == BotTurnRequested.type,
        or_(EventRecord.payload["memory_actor_id"].astext.in_(actor_ids), owned_schedule),
    )


async def list_events(
    *,
    db: AsyncSession,
    bot_ids: Sequence[str],
    event_types: Sequence[str],
    actor_ids: Sequence[str],
    user_id: UUID,
    before: UUID | None,
    limit: int,
) -> Sequence[tuple[UUID, str, str, datetime, UUID]]:
    visible_requests = (
        select(EventRecord.id)
        .where(
            EventRecord.payload["bot_id"].astext.in_(bot_ids),
            _visible_turn(actor_ids=actor_ids, user_id=user_id),
        )
        .correlate(None)
    )
    statement = select(
        EventRecord.id,
        cast(EventRecord.payload["bot_id"].astext, String()),
        EventRecord.type,
        EventRecord.occurred_at,
        EventRecord.correlation_id,
    ).where(
        EventRecord.payload["bot_id"].astext.in_(bot_ids),
        or_(
            EventRecord.type.in_(event_types),
            _visible_turn(actor_ids=actor_ids, user_id=user_id),
            and_(EventRecord.type.in_(TURN_OUTCOMES), EventRecord.causation_id.in_(visible_requests)),
        ),
    )
    if before is not None:
        statement = statement.where(EventRecord.id < before)
    result = await db.execute(statement.order_by(EventRecord.id.desc()).limit(limit))
    return result.tuples().all()


async def list_turns(
    *,
    db: AsyncSession,
    bot_ids: Sequence[str],
    actor_ids: Sequence[str],
    user_id: UUID,
    before: UUID | None,
    limit: int,
    conversation: str | None,
) -> Sequence[tuple[EventRecord, EventRecord | None, str | None]]:
    origin = aliased(EventRecord)
    outcome = aliased(EventRecord)
    statement = (
        select(EventRecord, outcome, cast(origin.payload["text"].astext, String()))
        .outerjoin(outcome, and_(outcome.causation_id == EventRecord.id, outcome.type.in_(TURN_OUTCOMES)))
        .outerjoin(origin, origin.id == EventRecord.causation_id)
        .where(
            _visible_turn(actor_ids=actor_ids, user_id=user_id),
            EventRecord.payload["bot_id"].astext.in_(bot_ids),
        )
    )
    if before is not None:
        statement = statement.where(EventRecord.id < before)
    if conversation is not None:
        statement = statement.where(EventRecord.payload["conversation_key"].astext == conversation)
    result = await db.execute(statement.order_by(EventRecord.id.desc()).limit(limit))
    return result.tuples().all()


async def list_notifications(
    db: AsyncSession, bot_ids: Sequence[str], user_id: UUID, limit: int
) -> Sequence[tuple[UUID, UUID, datetime, str | None, str]]:
    result = aliased(EventRecord)
    statement = (
        select(
            result.id,
            WorkflowLayout.bot_id,
            result.occurred_at,
            WorkflowLayout.destination,
            cast(result.payload["text"].astext, String()),
        )
        .select_from(EventRecord)
        .join(result, result.causation_id == EventRecord.id)
        .join(Subscription, cast(Subscription.id, String) == EventRecord.payload["subscription_id"].astext)
        .join(WorkflowLayout, WorkflowLayout.subscription_id == Subscription.id)
        .where(
            Subscription.created_by_user_id == user_id,
            WorkflowLayout.destination.is_not(None),
            result.type == BotTurnCompleted.type,
            EventRecord.payload["bot_id"].astext.in_(bot_ids),
            EventRecord.type == BotTurnRequested.type,
            EventRecord.payload["origin_plugin"].astext == "schedules",
            cast(WorkflowLayout.bot_id, String) == EventRecord.payload["bot_id"].astext,
        )
        .order_by(result.id.desc())
        .limit(limit)
    )
    return (await db.execute(statement)).tuples().all()
