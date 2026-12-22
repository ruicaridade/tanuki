from typing import override

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.bot import BotTurnError
from tanuki.lib.plugin import TurnSource
from tanuki.lib.prompts import TURN_CONTEXT_TEMPLATE, render
from tanuki.lib.registry import PluginRegistry
from tanuki.models.bot import Bot
from tanuki.proto import TurnInputProtocol
from tanuki.schema.events.api import ApiMessageReceived
from tanuki.schema.events.base import Conversational, Event
from tanuki.schema.events.bot import BotTurnRequested, TurnDelivery
from tanuki.schema.turn import SILENT_REPLY, TurnInput

PLUGIN_MISSING = "the plugin that started this turn is gone"


class TurnInputService(TurnInputProtocol):
    def __init__(self, db: AsyncSession, plugins: PluginRegistry, hop_limit: int) -> None:
        self.db = db
        self.plugins = plugins
        self.hop_limit = hop_limit

    @override
    async def compose(self, request: BotTurnRequested, origin: Event, bot: Bot) -> TurnInput | None:
        if isinstance(origin, ApiMessageReceived):
            return TurnInput(context="", text=origin.text)

        source = self._source(name=request.origin_plugin) or self._source(
            name=self.plugins.owner(event_type=origin.type)
        )

        if source is None:
            raise BotTurnError(reason=PLUGIN_MISSING)

        if isinstance(origin, Conversational) and origin.subscription_ids is not None:
            if request.subscription_id is None or request.subscription_id not in origin.subscription_ids:
                return None

            origin = origin.model_copy(update={"subscription_ids": frozenset({request.subscription_id})})

        turn = await source.compose_turn(db=self.db, event=origin, bot=bot)

        if turn is None:
            return None

        return turn.model_copy(update={"context": self._context(request=request, origin=origin, turn=turn)})

    def _source(self, name: str | None) -> TurnSource | None:
        return None if name is None else self.plugins.turn_source(name=name)

    def _context(self, request: BotTurnRequested, origin: Event, turn: TurnInput) -> str:
        if request.isolated:
            return request.instruction or turn.context

        return render(
            template=TURN_CONTEXT_TEMPLATE,
            source_context=turn.context,
            deliver_reply=request.delivery is TurnDelivery.ORIGIN,
            instruction=request.instruction,
            hops=origin.hops,
            hop_limit=self.hop_limit,
            silent_reply=SILENT_REPLY,
        )
