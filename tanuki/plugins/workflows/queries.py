from collections.abc import Sequence
from datetime import datetime
from uuid import UUID

from sqlalchemy import (
    String,
    and_,
    cast,
    delete,
    desc,
    or_,
    select,
)
from sqlalchemy.dialects.postgresql import JSONB
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import aliased

from tanuki.models.bot import Bot
from tanuki.models.event import EventRecord
from tanuki.models.subscription import Subscription
from tanuki.plugins.workflows.events import NotificationDelivered, StepReady
from tanuki.plugins.workflows.models import WorkflowDefinition
from tanuki.plugins.workflows.schema import WorkflowMetadata
from tanuki.schema.events.bot import BotTurnCompleted, BotTurnRequested
from tanuki.schema.subscription import SubscriptionDetail


async def list_workflows(
    db: AsyncSession, bot_ids: Sequence[UUID]
) -> Sequence[tuple[Subscription, WorkflowDefinition | None]]:
    result = await db.execute(
        select(Subscription, WorkflowDefinition)
        .outerjoin(WorkflowDefinition, WorkflowDefinition.subscription_id == Subscription.id)
        .where(Subscription.bot_id.in_(bot_ids), Subscription.event_type != StepReady.type)
        .order_by(Subscription.created_at.desc(), Subscription.id.desc())
    )
    return result.tuples().all()


async def find_subscription_for_update(db: AsyncSession, subscription_id: UUID) -> Subscription | None:
    result = await db.execute(
        select(Subscription).where(Subscription.id == subscription_id).with_for_update()
    )
    return result.scalar_one_or_none()


async def list_drafts(db: AsyncSession, bot_ids: list[UUID]) -> Sequence[WorkflowDefinition]:
    statement = (
        select(WorkflowDefinition)
        .where(WorkflowDefinition.bot_id.in_(bot_ids), WorkflowDefinition.draft.is_not(None))
        .order_by(WorkflowDefinition.subscription_id.desc())
    )
    return (await db.scalars(statement)).all()


async def create_definition(
    db: AsyncSession,
    subscription: Subscription | SubscriptionDetail,
    bot_id: UUID,
    definition: WorkflowMetadata,
) -> None:
    db.add(
        WorkflowDefinition(
            subscription_id=subscription.id,
            bot_id=bot_id,
            draft=subscription if isinstance(subscription, SubscriptionDetail) else None,
            title=definition.title,
            graph=definition.graph,
            positions=definition.positions,
            destination=definition.destination,
        )
    )
    await db.flush()


async def delete_definition(db: AsyncSession, subscription_id: UUID) -> None:
    await db.execute(delete(WorkflowDefinition).where(WorkflowDefinition.subscription_id == subscription_id))
    await db.flush()


async def delete_bot_definitions(db: AsyncSession, bot_id: UUID) -> None:
    dependent_draft = and_(
        WorkflowDefinition.draft.is_not(None),
        cast(WorkflowDefinition.graph, JSONB).contains({"steps": [{"bot_id": str(bot_id)}]}),
    )
    await db.execute(
        delete(WorkflowDefinition).where(or_(WorkflowDefinition.bot_id == bot_id, dependent_draft))
    )
    await db.flush()


async def find_definition(
    db: AsyncSession, subscription_id: UUID, *, lock: bool = False
) -> WorkflowDefinition | None:
    statement = select(WorkflowDefinition).where(WorkflowDefinition.subscription_id == subscription_id)
    if lock:
        statement = statement.with_for_update()
    return (await db.execute(statement)).scalar_one_or_none()


async def list_children(db: AsyncSession, subscription_id: UUID) -> Sequence[Subscription]:
    statement = select(Subscription).where(
        Subscription.event_type == StepReady.type,
        cast(Subscription.filter, JSONB)["conditions"][0]["value"].astext.startswith(f"{subscription_id}:"),
    )
    return (await db.execute(statement)).scalars().all()


async def list_notifications(
    db: AsyncSession, bot_ids: Sequence[str], user_id: UUID, limit: int
) -> Sequence[tuple[UUID, UUID, datetime, str | None, str]]:
    result = aliased(EventRecord)
    statement = (
        select(
            result.id,
            WorkflowDefinition.bot_id,
            result.occurred_at,
            WorkflowDefinition.destination,
            cast(result.payload["text"].astext, String()),
        )
        .select_from(EventRecord)
        .join(result, result.causation_id == EventRecord.id)
        .join(Subscription, cast(Subscription.id, String) == EventRecord.payload["subscription_id"].astext)
        .join(WorkflowDefinition, WorkflowDefinition.subscription_id == Subscription.id)
        .where(
            Subscription.created_by_user_id == user_id,
            WorkflowDefinition.destination.is_not(None),
            result.type == BotTurnCompleted.type,
            EventRecord.payload["bot_id"].astext.in_(bot_ids),
            EventRecord.type == BotTurnRequested.type,
            EventRecord.payload["origin_plugin"].astext == "schedules",
            cast(WorkflowDefinition.bot_id, String) == EventRecord.payload["bot_id"].astext,
        )
        .order_by(result.id.desc())
        .limit(limit)
    )
    delivered = (
        select(
            EventRecord.id,
            WorkflowDefinition.bot_id,
            EventRecord.occurred_at,
            cast(EventRecord.payload["title"].astext, String()),
            cast(EventRecord.payload["text"].astext, String()),
        )
        .join(
            WorkflowDefinition,
            cast(WorkflowDefinition.subscription_id, String) == EventRecord.payload["workflow_id"].astext,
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
        .join(WorkflowDefinition, Subscription.id == WorkflowDefinition.subscription_id)
        .where(
            WorkflowDefinition.bot_id != bot_id,
            cast(WorkflowDefinition.graph, JSONB).contains({"steps": [{"bot_id": str(bot_id)}]}),
        )
    )
    return (await db.execute(statement)).scalars().all()


async def list_definition_ids(db: AsyncSession, bot_id: UUID) -> Sequence[UUID]:
    result = await db.execute(
        select(WorkflowDefinition.subscription_id).where(WorkflowDefinition.bot_id == bot_id)
    )
    return result.scalars().all()


async def list_started_workflows(db: AsyncSession, correlation_id: UUID) -> set[str]:
    statement = select(EventRecord.payload["workflow_id"].astext).where(
        EventRecord.correlation_id == correlation_id, EventRecord.type == StepReady.type
    )
    return set(await db.scalars(statement))
