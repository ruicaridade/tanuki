from collections.abc import Sequence
from datetime import datetime
from uuid import UUID

from pydantic import JsonValue
from sqlalchemy import delete, exists, select
from sqlalchemy.dialects.postgresql import insert
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import aliased

from tanuki.models.event import EventRecord


async def create_event(
    db: AsyncSession,
    *,
    event_id: UUID,
    event_type: str,
    key: str,
    payload: dict[str, JsonValue],
    occurred_at: datetime,
    causation_id: UUID | None,
    correlation_id: UUID,
    trace_parent: str | None,
    hops: int,
) -> bool:
    statement = (
        insert(EventRecord)
        .values(
            id=event_id,
            type=event_type,
            key=key,
            payload=payload,
            occurred_at=occurred_at,
            causation_id=causation_id,
            correlation_id=correlation_id,
            trace_parent=trace_parent,
            hops=hops,
        )
        .on_conflict_do_nothing(index_elements=[EventRecord.key])
        .returning(EventRecord.id)
    )
    result = await db.execute(statement)
    await db.flush()
    return result.scalar_one_or_none() is not None


async def get_event_record(db: AsyncSession, event_id: UUID) -> EventRecord:
    result = await db.execute(select(EventRecord).where(EventRecord.id == event_id))
    return result.scalar_one()


async def exists_event_record(db: AsyncSession, event_id: UUID) -> bool:
    result = await db.execute(select(exists().where(EventRecord.id == event_id)))
    return result.scalar_one()


async def get_event_record_for_key(db: AsyncSession, key: str) -> EventRecord:
    result = await db.execute(select(EventRecord).where(EventRecord.key == key))
    return result.scalar_one()


async def exists_event_record_for_key(db: AsyncSession, key: str) -> bool:
    result = await db.execute(select(exists().where(EventRecord.key == key)))
    return result.scalar_one()


async def exists_caused_event(db: AsyncSession, causation_id: UUID, event_types: Sequence[str]) -> bool:
    result = await db.execute(
        select(exists().where(EventRecord.causation_id == causation_id, EventRecord.type.in_(event_types))),
    )
    return result.scalar_one()


async def exists_turn_outcome(db: AsyncSession, origin_event_id: UUID, event_types: Sequence[str]) -> bool:
    result = await db.execute(
        select(
            exists().where(
                EventRecord.correlation_id == origin_event_id,
                EventRecord.type.in_(event_types),
                EventRecord.payload["origin_event_id"].astext == str(origin_event_id),
            ),
        ),
    )
    return result.scalar_one()


async def get_turn_outcome(
    db: AsyncSession, origin_event_id: UUID, event_types: Sequence[str]
) -> EventRecord:
    result = await db.execute(
        select(EventRecord)
        .where(
            EventRecord.correlation_id == origin_event_id,
            EventRecord.type.in_(event_types),
            EventRecord.payload["origin_event_id"].astext == str(origin_event_id),
        )
        .order_by(EventRecord.occurred_at.desc())
        .limit(1),
    )
    return result.scalar_one()


async def exists_bot_turn(db: AsyncSession, event_type: str, bot_id: UUID, conversation_key: str) -> bool:
    result = await db.execute(
        select(
            exists().where(
                EventRecord.type == event_type,
                EventRecord.payload["bot_id"].astext == str(bot_id),
                EventRecord.payload["conversation_key"].astext == conversation_key,
            ),
        ),
    )
    return result.scalar_one()


async def get_last_bot_turn(
    db: AsyncSession, event_type: str, bot_id: UUID, conversation_key: str
) -> EventRecord:
    result = await db.execute(
        select(EventRecord)
        .where(
            EventRecord.type == event_type,
            EventRecord.payload["bot_id"].astext == str(bot_id),
            EventRecord.payload["conversation_key"].astext == conversation_key,
        )
        .order_by(EventRecord.occurred_at.desc())
        .limit(1),
    )
    return result.scalar_one()


async def list_pending_bot_turns(
    db: AsyncSession,
    *,
    event_type: str,
    outcome_types: Sequence[str],
    bot_id: UUID,
    conversation_key: str,
    after: datetime,
) -> Sequence[EventRecord]:
    outcome = aliased(EventRecord)
    answered = exists().where(outcome.causation_id == EventRecord.id, outcome.type.in_(outcome_types))
    result = await db.execute(
        select(EventRecord)
        .where(
            EventRecord.type == event_type,
            EventRecord.payload["bot_id"].astext == str(bot_id),
            EventRecord.payload["conversation_key"].astext == conversation_key,
            EventRecord.occurred_at > after,
            ~answered,
        )
        .order_by(EventRecord.occurred_at),
    )
    return result.scalars().all()


async def list_archivable_event_records(
    db: AsyncSession, before: datetime, limit: int
) -> Sequence[EventRecord]:
    result = await db.execute(
        select(EventRecord)
        .where(EventRecord.occurred_at < before)
        .order_by(EventRecord.occurred_at)
        .limit(limit),
    )
    return result.scalars().all()


async def delete_event_records(db: AsyncSession, event_ids: Sequence[UUID]) -> None:
    await db.execute(delete(EventRecord).where(EventRecord.id.in_(event_ids)))
    await db.flush()
