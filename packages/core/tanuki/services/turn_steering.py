from uuid import UUID

from tanuki.lib.engine.events import EventSink
from tanuki.lib.turns.participants import Participants
from tanuki.lib.turns.steering import Steer
from tanuki.models.bot import Bot
from tanuki.proto import TurnHistoryProtocol, TurnInputProtocol
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import BotTurnRequested, TurnSkipReason


class TurnSteeringService:
    def __init__(self, events: EventSink, history: TurnHistoryProtocol, inputs: TurnInputProtocol) -> None:
        self.events = events
        self.history = history
        self.inputs = inputs

    def follow(self, running: BotTurnRequested, origin: Event, bot: Bot, participants: Participants) -> Steer:
        declined: set[UUID] = set()

        async def steer() -> list[str]:
            texts: list[str] = []

            for request in await self.history.list_pending_turns(request=running):
                if request.id in declined:
                    break

                follow_up = await self.events.store.get_event(
                    db=self.events.db, event_id=request.origin_event_id
                )

                if follow_up is None:
                    continue

                text = await self._read(
                    running=running, origin=origin, request=request, follow_up=follow_up, bot=bot
                )

                if text is None:
                    declined.add(request.id)
                    break

                texts.append(text)
                participants.join(request.initiator_user_id)
                await self.events.emit(
                    event=request.skipped(reason=TurnSkipReason.ANSWERED, answered_by=running.origin_event_id)
                )

            return texts

        return steer

    async def _read(
        self,
        *,
        running: BotTurnRequested,
        origin: Event,
        request: BotTurnRequested,
        follow_up: Event,
        bot: Bot,
    ) -> str | None:
        if follow_up.hops > origin.hops or not request.continues(running=running):
            return None

        turn = await self.inputs.compose(request=request, origin=follow_up, bot=bot)
        return turn.text if turn is not None and turn.steerable else None
