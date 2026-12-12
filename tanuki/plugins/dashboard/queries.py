from collections.abc import Sequence
from datetime import datetime
from uuid import UUID

from sqlalchemy import String, and_, case, cast, delete, desc, func, or_, select
from sqlalchemy.dialects.postgresql import JSONB
from sqlalchemy.engine import RowMapping
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import aliased

from tanuki.lib.memory import PUBLIC_MEMORY_ACTOR
from tanuki.models.bot import Bot
from tanuki.models.connection import BotConnection
from tanuki.models.event import EventRecord
from tanuki.models.subscription import Subscription
from tanuki.plugins.dashboard.events import NotificationDelivered, StepReady
from tanuki.plugins.dashboard.models import WorkflowLayout
from tanuki.plugins.dashboard.schema import WorkflowMetadata
from tanuki.schema.events.bot import TURN_OUTCOMES, BotTurnCompleted, BotTurnRequested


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
        .where(Subscription.bot_id.in_(bot_ids), Subscription.event_type != StepReady.type)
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
            graph=layout.graph,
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


async def find_layout(
    db: AsyncSession, subscription_id: UUID, *, lock: bool = False
) -> WorkflowLayout | None:
    statement = select(WorkflowLayout).where(WorkflowLayout.subscription_id == subscription_id)
    if lock:
        statement = statement.with_for_update()
    return (await db.execute(statement)).scalar_one_or_none()


async def list_children(db: AsyncSession, subscription_id: UUID) -> Sequence[Subscription]:
    statement = select(Subscription).where(
        Subscription.event_type == StepReady.type,
        cast(Subscription.filter, JSONB)["conditions"][0]["value"].astext.startswith(f"{subscription_id}:"),
    )
    return (await db.execute(statement)).scalars().all()


async def list_events(
    *,
    db: AsyncSession,
    bot_ids: Sequence[str],
    event_types: Sequence[str],
    before: UUID | None,
    limit: int,
) -> Sequence[tuple[UUID, str, str, datetime, UUID]]:
    statement = select(
        EventRecord.id,
        cast(EventRecord.payload["bot_id"].astext, String()),
        EventRecord.type,
        EventRecord.occurred_at,
        EventRecord.correlation_id,
    ).where(
        EventRecord.payload["bot_id"].astext.in_(bot_ids),
        EventRecord.type.in_(event_types),
    )
    if before is not None:
        statement = statement.where(EventRecord.id < before)
    result = await db.execute(statement.order_by(EventRecord.id.desc()).limit(limit))
    return result.tuples().all()


async def list_turns(
    *,
    db: AsyncSession,
    bot_ids: Sequence[str],
    editable: Sequence[str],
    before: UUID | None,
    limit: int,
) -> Sequence[RowMapping]:
    origin = aliased(EventRecord)
    outcome = aliased(EventRecord)
    source = EventRecord.payload["origin_plugin"].astext
    identifier = EventRecord.payload["bot_id"].astext
    public = EventRecord.payload["memory_actor_id"].astext == PUBLIC_MEMORY_ACTOR
    automation = and_(source.in_(["schedules", "dashboard"]), identifier.in_(editable))
    prompt = case(
        (automation, EventRecord.payload["instruction"].astext),
        (public, origin.payload["text"].astext),
    )
    statement = (
        select(
            EventRecord.id,
            identifier.label("bot_id"),
            func.coalesce(source, "api").label("source"),
            EventRecord.occurred_at,
            outcome.occurred_at.label("completed_at"),
            outcome.type.label("outcome"),
            func.coalesce(origin.type, "event").label("trigger"),
            prompt.label("prompt"),
            case((or_(public, automation), False), else_=True).label("private"),
            outcome.payload["usage"].label("usage"),
            EventRecord.correlation_id,
            EventRecord.payload["origin_event_id"].astext.label("origin_id"),
            EventRecord.payload["subscription_id"].astext.label("subscription_id"),
        )
        .select_from(EventRecord)
        .outerjoin(outcome, and_(outcome.causation_id == EventRecord.id, outcome.type.in_(TURN_OUTCOMES)))
        .outerjoin(origin, origin.id == EventRecord.causation_id)
        .where(
            EventRecord.type == BotTurnRequested.type,
            identifier.in_(bot_ids),
            or_(public, identifier.in_(editable)),
        )
    )
    if before is not None:
        statement = statement.where(EventRecord.id < before)
    result = await db.execute(statement.order_by(EventRecord.id.desc()).limit(limit))
    return result.mappings().all()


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
    delivered = (
        select(
            EventRecord.id,
            WorkflowLayout.bot_id,
            EventRecord.occurred_at,
            cast(EventRecord.payload["title"].astext, String()),
            cast(EventRecord.payload["text"].astext, String()),
        )
        .join(
            WorkflowLayout,
            cast(WorkflowLayout.subscription_id, String) == EventRecord.payload["workflow_id"].astext,
        )
        .where(
            EventRecord.type == NotificationDelivered.type,
            EventRecord.payload["user_id"].astext == str(user_id),
            EventRecord.payload["bot_id"].astext.in_(bot_ids),
        )
    )
    combined = statement.union_all(delivered).order_by(desc("id")).limit(limit)
    return (await db.execute(combined)).tuples().all()


async def list_workflow_bots(db: AsyncSession, bot_ids: set[UUID]) -> Sequence[Bot]:
    result = await db.execute(select(Bot).where(Bot.id.in_(bot_ids)))
    return result.scalars().all()


async def list_dependent_subscriptions(db: AsyncSession, bot_id: UUID) -> Sequence[Subscription]:
    statement = (
        select(Subscription)
        .join(WorkflowLayout, Subscription.id == WorkflowLayout.subscription_id)
        .where(
            WorkflowLayout.bot_id != bot_id,
            cast(WorkflowLayout.graph, JSONB).contains({"steps": [{"bot_id": str(bot_id)}]}),
        )
    )
    return (await db.execute(statement)).scalars().all()


async def list_layout_ids(db: AsyncSession, bot_id: UUID) -> Sequence[UUID]:
    result = await db.execute(select(WorkflowLayout.subscription_id).where(WorkflowLayout.bot_id == bot_id))
    return result.scalars().all()
