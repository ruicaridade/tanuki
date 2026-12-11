from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.queries import event as records
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import BotTurnCompleted, BotTurnFailed, BotTurnRequested, BotTurnSkipped
from tanuki.schema.events.catalog import EventCatalog

TURN_OUTCOMES = (BotTurnCompleted.type, BotTurnSkipped.type, BotTurnFailed.type)


class TurnHistory:
    def __init__(self, catalog: EventCatalog) -> None:
        self.catalog = catalog

    async def find_turn_outcome(self, db: AsyncSession, origin_event_id: UUID) -> Event | None:
        record = await records.find_turn_outcome(
            db=db, origin_event_id=origin_event_id, event_types=TURN_OUTCOMES
        )
        return None if record is None else self.catalog.parse(event_type=record.type, payload=record.payload)

    async def list_pending_turns(self, db: AsyncSession, request: BotTurnRequested) -> list[BotTurnRequested]:
        pending = await records.list_pending_bot_turns(
            db=db,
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

    async def find_last_turn(
        self, db: AsyncSession, bot_id: UUID, conversation_key: str
    ) -> BotTurnCompleted | None:
        record = await records.find_last_bot_turn(
            db=db, event_type=BotTurnCompleted.type, bot_id=bot_id, conversation_key=conversation_key
        )
        turn = None if record is None else self.catalog.parse(event_type=record.type, payload=record.payload)
        return turn if isinstance(turn, BotTurnCompleted) else None
