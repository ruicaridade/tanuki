from collections.abc import Sequence
from datetime import datetime
from uuid import UUID

from pydantic import JsonValue
from sqlalchemy import and_, delete, exists, func, or_, select
from sqlalchemy.dialects.postgresql import insert
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import aliased, joinedload

from tanuki.models.event import EventRecord, Invocation, InvocationKey
from tanuki.schema.invocation import ConcurrencyKey, InvocationStatus

NOTIFY_CHANNEL = "tanuki_events"
FINISHED_STATUSES = (InvocationStatus.DONE, InvocationStatus.FAILED)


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


async def create_invocation(
    db: AsyncSession,
    *,
    invocation_id: UUID,
    event_id: UUID,
    handler: str,
    max_attempts: int,
    available_at: datetime,
    keys: Sequence[ConcurrencyKey],
) -> None:
    db.add(
        Invocation(
            id=invocation_id,
            event_id=event_id,
            handler=handler,
            status=InvocationStatus.PENDING,
            attempts=0,
            max_attempts=max_attempts,
            available_at=available_at,
        ),
    )
    await db.flush()
    db.add_all([InvocationKey(invocation_id=invocation_id, key=key.key, limit=key.limit) for key in keys])
    await db.flush()


async def create_notification(db: AsyncSession) -> None:
    await db.execute(select(func.pg_notify(NOTIFY_CHANNEL, "")))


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


async def list_claimable_invocations(db: AsyncSession, now: datetime, limit: int) -> Sequence[Invocation]:
    candidate_key = aliased(InvocationKey)
    running_key = aliased(InvocationKey)
    running = aliased(Invocation)
    busy = (
        select(func.count())
        .select_from(running_key)
        .join(running, running.id == running_key.invocation_id)
        .where(
            running_key.key == candidate_key.key,
            running.id != Invocation.id,
            running.status == InvocationStatus.RUNNING,
            running.lease_expires_at > now,
        )
        .scalar_subquery()
    )
    saturated = exists().where(candidate_key.invocation_id == Invocation.id, busy >= candidate_key.limit)
    claimable = or_(
        and_(Invocation.status == InvocationStatus.PENDING, Invocation.available_at <= now),
        and_(Invocation.status == InvocationStatus.RUNNING, Invocation.lease_expires_at <= now),
    )
    result = await db.execute(
        select(Invocation)
        .options(joinedload(Invocation.event))
        .where(claimable, ~saturated)
        .order_by(Invocation.available_at)
        .limit(limit)
        .with_for_update(skip_locked=True, of=Invocation),
    )
    return result.scalars().all()


async def exists_running_invocation_key(db: AsyncSession, keys: Sequence[str], now: datetime) -> bool:
    result = await db.execute(
        select(
            exists()
            .where(InvocationKey.key.in_(keys))
            .where(InvocationKey.invocation_id == Invocation.id)
            .where(Invocation.status == InvocationStatus.RUNNING, Invocation.lease_expires_at > now)
        )
    )
    return result.scalar_one()


async def get_invocation(db: AsyncSession, invocation_id: UUID) -> Invocation:
    result = await db.execute(select(Invocation).where(Invocation.id == invocation_id))
    return result.scalar_one()


async def update_invocation_claim(
    db: AsyncSession, invocation: Invocation, *, lease_expires_at: datetime
) -> Invocation:
    invocation.status = InvocationStatus.RUNNING
    invocation.attempts += 1
    invocation.lease_expires_at = lease_expires_at
    await db.flush()
    return invocation


async def update_invocation_result(
    db: AsyncSession,
    invocation: Invocation,
    *,
    status: InvocationStatus,
    available_at: datetime | None,
    failure_reason: str | None,
) -> Invocation:
    invocation.status = status
    invocation.lease_expires_at = None
    invocation.failure_reason = failure_reason

    if available_at is not None:
        invocation.available_at = available_at

    await db.flush()
    return invocation


async def list_archivable_event_records(
    db: AsyncSession, before: datetime, limit: int
) -> Sequence[EventRecord]:
    unfinished = exists().where(
        Invocation.event_id == EventRecord.id, Invocation.status.not_in(FINISHED_STATUSES)
    )
    result = await db.execute(
        select(EventRecord)
        .where(EventRecord.occurred_at < before, ~unfinished)
        .order_by(EventRecord.occurred_at)
        .limit(limit),
    )
    return result.scalars().all()


async def list_event_invocations(db: AsyncSession, event_ids: Sequence[UUID]) -> Sequence[Invocation]:
    result = await db.execute(
        select(Invocation).where(Invocation.event_id.in_(event_ids)).order_by(Invocation.created_at)
    )
    return result.scalars().all()


async def delete_event_records(db: AsyncSession, event_ids: Sequence[UUID]) -> None:
    await db.execute(delete(EventRecord).where(EventRecord.id.in_(event_ids)))
    await db.flush()
