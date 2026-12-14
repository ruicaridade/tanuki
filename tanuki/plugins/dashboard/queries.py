from collections.abc import Sequence
from datetime import datetime
from uuid import UUID

from sqlalchemy import (
    BigInteger,
    ColumnElement,
    Numeric,
    String,
    and_,
    case,
    cast,
    delete,
    desc,
    func,
    or_,
    select,
)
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
from tanuki.plugins.dashboard.models import ChatThread, WorkflowLayout
from tanuki.plugins.dashboard.schema import TurnScope, WorkflowMetadata
from tanuki.schema.events.api import ApiMessageReceived
from tanuki.schema.events.bot import TURN_OUTCOMES, BotTurnCompleted, BotTurnRequested
from tanuki.schema.subscription import SubscriptionDetail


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


async def list_drafts(db: AsyncSession, bot_ids: list[UUID]) -> Sequence[WorkflowLayout]:
    statement = (
        select(WorkflowLayout)
        .where(WorkflowLayout.bot_id.in_(bot_ids), WorkflowLayout.draft.is_not(None))
        .order_by(WorkflowLayout.subscription_id.desc())
    )
    return (await db.scalars(statement)).all()


async def create_layout(
    db: AsyncSession, subscription: Subscription | SubscriptionDetail, bot_id: UUID, layout: WorkflowMetadata
) -> None:
    db.add(
        WorkflowLayout(
            subscription_id=subscription.id,
            bot_id=bot_id,
            draft=subscription if isinstance(subscription, SubscriptionDetail) else None,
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
    dependent_draft = and_(
        WorkflowLayout.draft.is_not(None),
        cast(WorkflowLayout.graph, JSONB).contains({"steps": [{"bot_id": str(bot_id)}]}),
    )
    await db.execute(delete(WorkflowLayout).where(or_(WorkflowLayout.bot_id == bot_id, dependent_draft)))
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


def _visible_turns(scope: TurnScope) -> ColumnElement[bool]:
    identifier = EventRecord.payload["bot_id"].astext
    visible = and_(
        EventRecord.type == BotTurnRequested.type,
        identifier.in_(scope.bot_ids),
        or_(
            EventRecord.payload["memory_actor_id"].astext == PUBLIC_MEMORY_ACTOR,
            identifier.in_(scope.editable),
        ),
    )
    if scope.since is not None:
        return and_(visible, EventRecord.occurred_at >= scope.since)
    return visible


async def list_usage(db: AsyncSession, scope: TurnScope) -> Sequence[RowMapping]:
    outcome = aliased(EventRecord)
    identifier = EventRecord.payload["bot_id"].astext
    usage = outcome.payload["usage"]
    cost = cast(usage["cost_usd"].astext, Numeric)
    inputs = cast(usage["input_tokens"].astext, BigInteger)
    outputs = cast(usage["output_tokens"].astext, BigInteger)
    statement = (
        select(
            identifier.label("bot_id"),
            func.count().label("turns"),
            func.count(inputs).label("metered"),
            func.count(cost).label("priced"),
            func.coalesce(func.sum(inputs), 0).label("input_tokens"),
            func.coalesce(func.sum(outputs), 0).label("output_tokens"),
            func.sum(cost).label("cost_usd"),
        )
        .select_from(EventRecord)
        .join(outcome, and_(outcome.causation_id == EventRecord.id, outcome.type == BotTurnCompleted.type))
        .where(_visible_turns(scope=scope))
        .group_by(func.rollup(identifier))
        .order_by(func.grouping(identifier).desc(), func.sum(cost).desc().nulls_last(), identifier)
    )
    return (await db.execute(statement)).mappings().all()


async def list_turns(
    *,
    db: AsyncSession,
    scope: TurnScope,
    before: UUID | None,
    limit: int,
) -> Sequence[RowMapping]:
    origin = aliased(EventRecord)
    outcome = aliased(EventRecord)
    source = EventRecord.payload["origin_plugin"].astext
    identifier = EventRecord.payload["bot_id"].astext
    public = EventRecord.payload["memory_actor_id"].astext == PUBLIC_MEMORY_ACTOR
    automation = and_(source.in_(["schedules", "dashboard"]), identifier.in_(scope.editable))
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
            func.coalesce(origin.payload["trigger_type"].astext, origin.type, "event").label("trigger"),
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
        .where(_visible_turns(scope=scope))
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


async def list_threads(
    *,
    db: AsyncSession,
    user_id: UUID,
    bot_ids: Sequence[UUID],
    archived: bool,
    before: UUID | None,
    search: str,
    limit: int,
) -> Sequence[ChatThread]:
    statement = select(ChatThread).where(
        ChatThread.user_id == user_id, ChatThread.bot_id.in_(bot_ids), ChatThread.archived == archived
    )
    if before is not None:
        statement = statement.where(ChatThread.last_message_id < before)
    if search:
        statement = statement.where(ChatThread.title.icontains(search, autoescape=True))
    return (await db.scalars(statement.order_by(ChatThread.last_message_id.desc()).limit(limit))).all()


async def find_thread(
    db: AsyncSession, user_id: UUID, bot_id: UUID, thread_id: UUID, *, lock: bool = False
) -> ChatThread | None:
    statement = select(ChatThread).where(
        ChatThread.user_id == user_id, ChatThread.bot_id == bot_id, ChatThread.id == thread_id
    )
    if lock:
        statement = statement.with_for_update()
    return await db.scalar(statement)


async def create_thread(
    *,
    db: AsyncSession,
    thread_id: UUID,
    user_id: UUID,
    bot_id: UUID,
    title: str,
    message_id: UUID,
    at: datetime,
) -> ChatThread:
    thread = ChatThread(
        id=thread_id, user_id=user_id, bot_id=bot_id, title=title, last_message_id=message_id, updated_at=at
    )
    db.add(thread)
    await db.flush()
    return thread


async def update_thread(
    *,
    db: AsyncSession,
    thread: ChatThread,
    title: str,
    archived: bool,
    last_message_id: UUID,
    updated_at: datetime,
) -> None:
    thread.title = title
    thread.archived = archived
    thread.last_message_id = last_message_id
    thread.updated_at = updated_at
    await db.flush()


async def delete_bot_threads(db: AsyncSession, bot_id: UUID) -> None:
    await db.execute(delete(ChatThread).where(ChatThread.bot_id == bot_id))
    await db.flush()


async def list_thread_messages(
    db: AsyncSession, thread: ChatThread, before: UUID | None, limit: int
) -> Sequence[RowMapping]:
    request = aliased(EventRecord)
    outcome = aliased(EventRecord)
    statement = (
        select(
            EventRecord.id,
            EventRecord.occurred_at,
            EventRecord.payload["text"].astext.label("text"),
            outcome.type.label("outcome"),
            outcome.payload["text"].astext.label("reply"),
        )
        .select_from(EventRecord)
        .join(request, and_(request.type == BotTurnRequested.type, request.causation_id == EventRecord.id))
        .outerjoin(outcome, and_(outcome.causation_id == request.id, outcome.type.in_(TURN_OUTCOMES)))
        .where(
            EventRecord.type == ApiMessageReceived.type,
            EventRecord.payload["user_id"].astext == str(thread.user_id),
            EventRecord.payload["bot_id"].astext == str(thread.bot_id),
            EventRecord.payload["session_id"].astext == thread.id.hex,
        )
    )
    if before is not None:
        statement = statement.where(EventRecord.id < before)
    result = await db.execute(statement.order_by(EventRecord.id.desc()).limit(limit))
    return result.mappings().all()


async def list_started_workflows(db: AsyncSession, correlation_id: UUID) -> set[str]:
    statement = select(EventRecord.payload["workflow_id"].astext).where(
        EventRecord.correlation_id == correlation_id, EventRecord.type == StepReady.type
    )
    return set(await db.scalars(statement))
