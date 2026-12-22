from collections.abc import Sequence
from datetime import datetime
from uuid import UUID

from pydantic import JsonValue
from sqlalchemy import String, delete, exists, select, tuple_, type_coerce, update
from sqlalchemy.dialects.postgresql import insert
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import aliased

from tanuki.models.event import EventKey, EventRecord, PendingHook
from tanuki.schema.hook import HookRun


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
    claimed = await db.scalar(
        insert(EventKey).values(key=key).on_conflict_do_nothing().returning(EventKey.key)
    )

    if claimed is None:
        return False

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


async def find_event_record(db: AsyncSession, event_id: UUID) -> EventRecord | None:
    result = await db.execute(select(EventRecord).where(EventRecord.id == event_id))
    return result.scalar_one_or_none()


async def find_event_record_for_key(db: AsyncSession, key: str) -> EventRecord | None:
    result = await db.execute(select(EventRecord).where(EventRecord.key == key))
    return result.scalar_one_or_none()


async def exists_caused_event(db: AsyncSession, causation_id: UUID, event_types: Sequence[str]) -> bool:
    result = await db.execute(
        select(exists().where(EventRecord.causation_id == causation_id, EventRecord.type.in_(event_types))),
    )
    return result.scalar_one()


async def find_turn_outcome(
    db: AsyncSession, origin_event_id: UUID, event_types: Sequence[str]
) -> EventRecord | None:
    result = await db.execute(
        select(EventRecord)
        .where(
            EventRecord.correlation_id == origin_event_id,
            EventRecord.type.in_(event_types),
            EventRecord.payload["origin_event_id"].astext == str(origin_event_id),
        )
        .order_by(EventRecord.occurred_at.desc(), EventRecord.id.desc())
        .limit(1),
    )
    return result.scalar_one_or_none()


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


async def find_last_bot_turn(
    db: AsyncSession, event_type: str, bot_id: UUID, conversation_key: str
) -> EventRecord | None:
    result = await db.execute(
        select(EventRecord)
        .where(
            EventRecord.type == event_type,
            EventRecord.payload["bot_id"].astext == str(bot_id),
            EventRecord.payload["conversation_key"].astext == conversation_key,
        )
        .order_by(EventRecord.occurred_at.desc(), EventRecord.id.desc())
        .limit(1),
    )
    return result.scalar_one_or_none()


async def list_pending_bot_turns(
    db: AsyncSession,
    *,
    event_type: str,
    outcome_types: Sequence[str],
    bot_id: UUID,
    conversation_key: str,
    after: datetime,
    after_id: UUID,
) -> Sequence[EventRecord]:
    outcome = aliased(EventRecord)
    answered = exists().where(outcome.causation_id == EventRecord.id, outcome.type.in_(outcome_types))
    result = await db.execute(
        select(EventRecord)
        .where(
            EventRecord.type == event_type,
            EventRecord.payload["bot_id"].astext == str(bot_id),
            EventRecord.payload["conversation_key"].astext == conversation_key,
            tuple_(EventRecord.occurred_at, EventRecord.id) > tuple_(after, after_id),
            ~answered,
        )
        .order_by(EventRecord.occurred_at, EventRecord.id),
    )
    return result.scalars().all()


async def list_archivable_event_records(
    db: AsyncSession, before: datetime, limit: int
) -> Sequence[EventRecord]:
    result = await db.execute(
        select(EventRecord)
        .where(
            EventRecord.occurred_at < before,
            ~exists().where(PendingHook.correlation_id == EventRecord.correlation_id),
        )
        .with_for_update(skip_locked=True)
        .order_by(EventRecord.occurred_at, EventRecord.id)
        .limit(limit),
    )
    return result.scalars().all()


async def delete_event_records(db: AsyncSession, event_ids: Sequence[UUID]) -> None:
    await db.execute(delete(EventRecord).where(EventRecord.id.in_(event_ids)))
    await db.flush()


async def create_pending_hooks(
    db: AsyncSession, event_id: UUID, correlation_id: UUID, runs: Sequence[HookRun]
) -> None:
    db.add_all(
        [
            PendingHook(
                event_id=event_id,
                correlation_id=correlation_id,
                hook=run.hook,
                queue=run.queue,
                partition=run.partition,
            )
            for run in runs
        ]
    )
    await db.flush()


async def delete_pending_hook(db: AsyncSession, event_id: UUID, hook: str) -> None:
    await db.execute(delete(PendingHook).where(PendingHook.event_id == event_id, PendingHook.hook == hook))
    await db.flush()


async def update_pending_hook_failure(
    db: AsyncSession, event_id: UUID, hook: str, failure_id: UUID | None
) -> None:
    await db.execute(
        update(PendingHook)
        .where(PendingHook.event_id == event_id, PendingHook.hook == hook)
        .values(failure_id=failure_id)
    )
    await db.flush()


async def find_failed_hook(db: AsyncSession, failure_id: UUID) -> PendingHook | None:
    return await db.scalar(select(PendingHook).where(PendingHook.failure_id == failure_id).with_for_update())


async def list_failed_hooks(db: AsyncSession, before: UUID | None, limit: int) -> Sequence[EventRecord]:
    statement = select(EventRecord).join(PendingHook, PendingHook.failure_id == EventRecord.id)
    if before is not None:
        statement = statement.where(EventRecord.id < before)

    return (await db.scalars(statement.order_by(EventRecord.id.desc()).limit(limit))).all()


async def list_pending_partitions(db: AsyncSession, queue: str, partitions: Sequence[str]) -> Sequence[str]:
    result = await db.scalars(
        select(PendingHook.partition)
        .where(
            PendingHook.queue == queue,
            PendingHook.partition.in_(partitions),
            PendingHook.failure_id.is_(None),
        )
        .distinct()
    )
    return [partition for partition in result if partition is not None]


async def list_conversation_bots(
    db: AsyncSession, event_type: str, bot_ids: Sequence[UUID], conversation_key: str
) -> Sequence[str]:
    bot_id = type_coerce(EventRecord.payload["bot_id"].astext, String())
    result = await db.scalars(
        select(bot_id)
        .where(
            EventRecord.type == event_type,
            bot_id.in_([str(identifier) for identifier in bot_ids]),
            EventRecord.payload["conversation_key"].astext == conversation_key,
        )
        .distinct()
    )
    return result.all()


async def update_pending_hook_operation(
    db: AsyncSession, event_id: UUID, hook: str, operation_id: UUID
) -> bool:
    claimed = await db.scalar(
        update(PendingHook)
        .where(
            PendingHook.event_id == event_id,
            PendingHook.hook == hook,
            PendingHook.operation_id.is_(None),
        )
        .values(operation_id=operation_id)
        .returning(PendingHook.event_id)
    )
    await db.flush()
    return claimed is not None


async def delete_pending_hook_operation(
    db: AsyncSession, event_id: UUID, hook: str, operation_id: UUID
) -> None:
    await db.execute(
        update(PendingHook)
        .where(
            PendingHook.event_id == event_id,
            PendingHook.hook == hook,
            PendingHook.operation_id == operation_id,
        )
        .values(operation_id=None)
    )
    await db.flush()


async def find_pending_hook(db: AsyncSession, event_id: UUID, hook: str) -> PendingHook | None:
    return await db.get(PendingHook, (event_id, hook))
