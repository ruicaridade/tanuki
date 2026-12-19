from typing import override
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.proto import TurnHistoryProtocol
from tanuki.queries import event as records
from tanuki.schema.events.bot import (
    TURN_OUTCOME_TYPES,
    TURN_OUTCOMES,
    BotTurnCompleted,
    BotTurnRequested,
    TurnOutcome,
)
from tanuki.schema.events.catalog import EventCatalog


class TurnHistoryService(TurnHistoryProtocol):
    def __init__(self, db: AsyncSession, catalog: EventCatalog) -> None:
        self.db = db
        self.catalog = catalog

    @override
    async def find_turn_outcome(self, origin_event_id: UUID) -> TurnOutcome | None:
        record = await records.find_turn_outcome(
            db=self.db, origin_event_id=origin_event_id, event_types=TURN_OUTCOMES
        )
        if record is None:
            return None

        outcome = self.catalog.parse(event_type=record.type, payload=record.payload)
        return outcome if isinstance(outcome, TURN_OUTCOME_TYPES) else None

    @override
    async def list_pending_turns(self, request: BotTurnRequested) -> list[BotTurnRequested]:
        pending = await records.list_pending_bot_turns(
            db=self.db,
            event_type=BotTurnRequested.type,
            outcome_types=TURN_OUTCOMES,
            bot_id=request.bot_id,
            conversation_key=request.conversation_key,
            after=request.occurred_at,
            after_id=request.id,
        )
        return [
            turn
            for record in pending
            if isinstance(
                turn := self.catalog.parse(event_type=record.type, payload=record.payload), BotTurnRequested
            )
        ]

    @override
    async def find_last_turn(self, bot_id: UUID, conversation_key: str) -> BotTurnCompleted | None:
        record = await records.find_last_bot_turn(
            db=self.db, event_type=BotTurnCompleted.type, bot_id=bot_id, conversation_key=conversation_key
        )
        turn = None if record is None else self.catalog.parse(event_type=record.type, payload=record.payload)
        return turn if isinstance(turn, BotTurnCompleted) else None
