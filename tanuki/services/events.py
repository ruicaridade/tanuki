import json
from collections.abc import Sequence
from datetime import datetime, timedelta
from uuid import UUID

from pydantic import JsonValue, TypeAdapter
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.queue import ReactionQueue
from tanuki.lib.tracing import current_trace_parent
from tanuki.models.event import EventRecord
from tanuki.proto import EventMatchProtocol
from tanuki.queries import event as records
from tanuki.schema.events.base import Event, parse_event
from tanuki.schema.events.bot import BotTurnCompleted, BotTurnFailed, BotTurnRequested, BotTurnSkipped
from tanuki.schema.reaction import ArchivedEvent

TURN_OUTCOMES = (BotTurnCompleted.type, BotTurnSkipped.type, BotTurnFailed.type)
PAYLOAD: TypeAdapter[dict[str, JsonValue]] = TypeAdapter(dict[str, JsonValue])


class EventStore:
    def __init__(self, matcher: EventMatchProtocol, queue: ReactionQueue) -> None:
        self.matcher = matcher
        self.queue = queue

    async def append(self, db: AsyncSession, events: Sequence[Event], delay: timedelta | None = None) -> None:
        for event in events:
            reactions = await self.matcher.match(db=db, event=event)

            if not reactions and not event.store_unmatched:
                continue

            if not await _store_event(db=db, event=event):
                continue

            for reaction in reactions:
                await self.queue.enqueue(db=db, event_id=event.id, reaction=reaction, delay=delay)

    async def take_archivable(self, db: AsyncSession, before: datetime, limit: int) -> list[ArchivedEvent]:
        archivable = await records.list_archivable_event_records(db=db, before=before, limit=limit)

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

    async def list_pending_turns(self, db: AsyncSession, request: BotTurnRequested) -> list[BotTurnRequested]:
        pending = await records.list_pending_bot_turns(
            db=db,
            event_type=BotTurnRequested.type,
            outcome_types=TURN_OUTCOMES,
            bot_id=request.bot_id,
            conversation_key=request.conversation_key,
            after=request.occurred_at,
        )
        return [turn for record in pending if isinstance(turn := _parse(record=record), BotTurnRequested)]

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

    async def emit(self, event: Event, delay: timedelta | None = None) -> None:
        linked = event.model_copy(update={"trace_parent": event.trace_parent or current_trace_parent()})

        if self.cause is not None:
            linked = linked.model_copy(
                update={
                    "causation_id": event.causation_id or self.cause.id,
                    "correlation_id": event.correlation_id or self.cause.chain_id,
                    "hops": max(event.hops, self.cause.hops),
                },
            )

        await self.store.append(db=self.db, events=[linked], delay=delay)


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
