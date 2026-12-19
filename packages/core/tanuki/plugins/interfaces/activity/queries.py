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
    func,
    or_,
    select,
)
from sqlalchemy.engine import RowMapping
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import aliased

from tanuki.lib.memory import PUBLIC_MEMORY_ACTOR
from tanuki.models.event import EventRecord
from tanuki.plugins.interfaces.activity.schema import TurnScope
from tanuki.schema.events.bot import TURN_OUTCOMES, BotTurnCompleted, BotTurnRequested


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
    automation = and_(source.in_(scope.automation_sources), identifier.in_(scope.editable))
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
