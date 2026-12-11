from typing import override
from uuid import UUID, uuid7

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.session import BotMessageNotFoundError
from tanuki.lib.events import EventSink
from tanuki.lib.memory import private_memory_actor
from tanuki.lib.turn_history import TurnHistory
from tanuki.models.bot import Bot
from tanuki.models.user import User
from tanuki.proto import BotConversationProtocol
from tanuki.schema.bot import BotMessageCreate, BotMessageDetail, BotMessageStatus
from tanuki.schema.events.api import ApiMessageReceived
from tanuki.schema.events.bot import (
    BotTurnCompleted,
    BotTurnFailed,
    BotTurnRequested,
    BotTurnSkipped,
    TurnDelivery,
)

API_MEMORY_SCOPE = "api"


class BotMessageService(BotConversationProtocol):
    def __init__(self, db: AsyncSession, events: EventSink, history: TurnHistory) -> None:
        self.db = db
        self.events = events
        self.history = history

    @override
    async def send_message(self, bot: Bot, message: BotMessageCreate, user: User) -> BotMessageDetail:
        received = ApiMessageReceived(
            bot_id=bot.id,
            user_id=user.id,
            session_id=message.session_id or f"tanuki-{uuid7().hex}",
            text=message.text,
        )

        await self.events.emit(event=received)
        await self.events.emit(
            event=BotTurnRequested(
                causation_id=received.id,
                correlation_id=received.id,
                bot_id=bot.id,
                origin_event_id=received.id,
                origin_plugin=None,
                conversation_key=received.conversation_key,
                delivery=TurnDelivery.ORIGIN,
                initiator_user_id=user.id,
                subscription_id=None,
                actor_id=user.actor_id,
                memory_actor_id=private_memory_actor(API_MEMORY_SCOPE, user.actor_id),
                instruction=None,
            ),
        )
        return BotMessageDetail(
            message_id=received.id, session_id=received.session_id, status=BotMessageStatus.PENDING
        )

    @override
    async def read_message(self, bot: Bot, message_id: UUID, user: User) -> BotMessageDetail:
        received = await self.events.store.get_event(db=self.db, event_id=message_id)

        if (
            not isinstance(received, ApiMessageReceived)
            or received.bot_id != bot.id
            or received.user_id != user.id
        ):
            raise BotMessageNotFoundError(message_id=message_id)

        detail = BotMessageDetail(
            message_id=received.id, session_id=received.session_id, status=BotMessageStatus.PENDING
        )

        outcome = await self.history.find_turn_outcome(db=self.db, origin_event_id=received.id)

        if isinstance(outcome, BotTurnSkipped) and outcome.answered_by is not None:
            detail = detail.model_copy(update={"answered_by": outcome.answered_by})
            outcome = await self.history.find_turn_outcome(db=self.db, origin_event_id=outcome.answered_by)

        match outcome:
            case BotTurnCompleted(text=text):
                return detail.model_copy(update={"status": BotMessageStatus.COMPLETED, "text": text})
            case BotTurnSkipped(reason=reason):
                return detail.model_copy(update={"status": BotMessageStatus.SKIPPED, "reason": reason})
            case BotTurnFailed(reason=reason):
                return detail.model_copy(update={"status": BotMessageStatus.FAILED, "reason": reason})
            case _:
                return detail
