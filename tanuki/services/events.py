import json
from collections.abc import Sequence
from datetime import datetime, timedelta
from uuid import UUID, uuid7

from pydantic import JsonValue, TypeAdapter
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.clock import utc_now
from tanuki.lib.tracing import current_trace_parent
from tanuki.models.event import EventRecord
from tanuki.proto import EventMatchProtocol
from tanuki.queries import event as records
from tanuki.queries import lock as locks
from tanuki.schema.events.base import Event, parse_event
from tanuki.schema.events.bot import BotTurnCompleted, BotTurnFailed, BotTurnSkipped
from tanuki.schema.invocation import ArchivedEvent, ArchivedInvocation, InvocationClaim, InvocationStatus

TURN_OUTCOMES = (BotTurnCompleted.type, BotTurnSkipped.type, BotTurnFailed.type)
PAYLOAD: TypeAdapter[dict[str, JsonValue]] = TypeAdapter(dict[str, JsonValue])


class EventStore:
    def __init__(self, matcher: EventMatchProtocol, lease: timedelta, claim_lock_key: int) -> None:
        self.matcher = matcher
        self.lease = lease
        self.claim_lock_key = claim_lock_key

    async def append(
        self, db: AsyncSession, events: Sequence[Event], available_at: datetime | None = None
    ) -> None:
        scheduled = False

        for event in events:
            plans = await self.matcher.match(db=db, event=event)

            if not plans and not event.store_unmatched:
                continue

            created = await _store_event(db=db, event=event)

            if not created:
                continue

            for plan in plans:
                await records.create_invocation(
                    db=db,
                    invocation_id=uuid7(),
                    event_id=event.id,
                    handler=plan.handler,
                    max_attempts=plan.max_attempts,
                    available_at=available_at or event.occurred_at,
                    keys=plan.keys,
                )
                scheduled = True

        if scheduled:
            await records.create_notification(db=db)

    async def claim(self, db: AsyncSession) -> InvocationClaim | None:
        await locks.create_transaction_lock(db=db, key=self.claim_lock_key)
        now = utc_now()
        claimable = await records.list_claimable_invocations(db=db, now=now, limit=1)

        if not claimable:
            return None

        invocation = await records.update_invocation_claim(
            db=db, invocation=claimable[0], lease_expires_at=now + self.lease
        )
        return InvocationClaim(
            invocation_id=invocation.id,
            handler=invocation.handler,
            attempt=invocation.attempts,
            max_attempts=invocation.max_attempts,
            event=_parse(record=invocation.event),
        )

    async def complete(self, db: AsyncSession, claim: InvocationClaim) -> None:
        invocation = await records.get_invocation(db=db, invocation_id=claim.invocation_id)
        await records.update_invocation_result(
            db=db, invocation=invocation, status=InvocationStatus.DONE, available_at=None, failure_reason=None
        )

    async def retry(
        self, db: AsyncSession, claim: InvocationClaim, reason: str, available_at: datetime
    ) -> None:
        invocation = await records.get_invocation(db=db, invocation_id=claim.invocation_id)
        await records.update_invocation_result(
            db=db,
            invocation=invocation,
            status=InvocationStatus.PENDING,
            available_at=available_at,
            failure_reason=reason,
        )
        await records.create_notification(db=db)

    async def fail(self, db: AsyncSession, claim: InvocationClaim, reason: str) -> None:
        invocation = await records.get_invocation(db=db, invocation_id=claim.invocation_id)
        await records.update_invocation_result(
            db=db,
            invocation=invocation,
            status=InvocationStatus.FAILED,
            available_at=None,
            failure_reason=reason,
        )

    async def take_archivable(self, db: AsyncSession, before: datetime, limit: int) -> list[ArchivedEvent]:
        archivable = await records.list_archivable_event_records(db=db, before=before, limit=limit)
        invocations = await records.list_event_invocations(
            db=db, event_ids=[record.id for record in archivable]
        )

        return [
            ArchivedEvent(
                id=record.id,
                type=record.type,
                key=record.key,
                occurred_at=record.occurred_at,
                causation_id=record.causation_id,
                correlation_id=record.correlation_id,
                hops=record.hops,
                payload=json.dumps(record.payload),
                invocations=[
                    ArchivedInvocation(
                        handler=invocation.handler,
                        status=invocation.status,
                        attempts=invocation.attempts,
                        failure_reason=invocation.failure_reason,
                    )
                    for invocation in invocations
                    if invocation.event_id == record.id
                ],
            )
            for record in archivable
        ]

    async def forget(self, db: AsyncSession, event_ids: Sequence[UUID]) -> None:
        await records.delete_event_records(db=db, event_ids=event_ids)

    async def get_event(self, db: AsyncSession, event_id: UUID) -> Event | None:
        if not await records.exists_event_record(db=db, event_id=event_id):
            return None

        return _parse(record=await records.get_event_record(db=db, event_id=event_id))

    async def find_event(self, db: AsyncSession, key: str) -> Event | None:
        if not await records.exists_event_record_for_key(db=db, key=key):
            return None

        return _parse(record=await records.get_event_record_for_key(db=db, key=key))

    async def exists_caused(self, db: AsyncSession, causation_id: UUID, event_types: Sequence[str]) -> bool:
        return await records.exists_caused_event(db=db, causation_id=causation_id, event_types=event_types)

    async def find_turn_outcome(self, db: AsyncSession, origin_event_id: UUID) -> Event | None:
        if not await records.exists_turn_outcome(
            db=db, origin_event_id=origin_event_id, event_types=TURN_OUTCOMES
        ):
            return None

        return _parse(
            record=await records.get_turn_outcome(
                db=db, origin_event_id=origin_event_id, event_types=TURN_OUTCOMES
            )
        )

    async def exists_bot_turn(self, db: AsyncSession, bot_id: UUID, conversation_key: str) -> bool:
        return await records.exists_bot_turn(
            db=db, event_type=BotTurnCompleted.type, bot_id=bot_id, conversation_key=conversation_key
        )

    async def find_last_turn(
        self, db: AsyncSession, bot_id: UUID, conversation_key: str
    ) -> BotTurnCompleted | None:
        if not await self.exists_bot_turn(db=db, bot_id=bot_id, conversation_key=conversation_key):
            return None

        record = await records.get_last_bot_turn(
            db=db, event_type=BotTurnCompleted.type, bot_id=bot_id, conversation_key=conversation_key
        )
        turn = _parse(record=record)
        return turn if isinstance(turn, BotTurnCompleted) else None


class EventSink:
    def __init__(self, db: AsyncSession, store: EventStore, cause: Event | None = None) -> None:
        self.db = db
        self.store = store
        self.cause = cause

    async def emit(self, event: Event, available_at: datetime | None = None) -> None:
        linked = event.model_copy(update={"trace_parent": event.trace_parent or current_trace_parent()})

        if self.cause is not None:
            linked = linked.model_copy(
                update={
                    "causation_id": event.causation_id or self.cause.id,
                    "correlation_id": event.correlation_id or self.cause.chain_id,
                    "hops": max(event.hops, self.cause.hops),
                },
            )

        await self.store.append(db=self.db, events=[linked], available_at=available_at)


async def _store_event(db: AsyncSession, event: Event) -> bool:
    return await records.create_event(
        db=db,
        event_id=event.id,
        event_type=event.type,
        key=event.dedupe_key,
        payload=PAYLOAD.validate_python(event.model_dump(mode="json")),
        occurred_at=event.occurred_at,
        causation_id=event.causation_id,
        correlation_id=event.chain_id,
        trace_parent=event.trace_parent,
        hops=event.hops,
    )


def _parse(record: EventRecord) -> Event:
    return parse_event(event_type=record.type, payload=record.payload)
