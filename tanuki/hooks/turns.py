import hashlib
from datetime import timedelta
from typing import ClassVar, override
from uuid import UUID

from tanuki.errors.base import TanukiError
from tanuki.errors.bot import BotNotReadyError
from tanuki.lib.clock import utc_now
from tanuki.lib.dependencies import build_bot_service, build_conversation
from tanuki.lib.plugin import Fail, HookContext, Plugin, Retry, hook
from tanuki.lib.prompts import TURN_CONTEXT_TEMPLATE, render
from tanuki.proto.subscription import SubscriptionRunProtocol
from tanuki.queries import subscription as subscriptions
from tanuki.schema.events.base import Conversational, Event
from tanuki.schema.events.bot import (
    BotTurnCompleted,
    BotTurnFailed,
    BotTurnRequested,
    BotTurnSkipped,
    TurnSkipReason,
)
from tanuki.schema.invocation import ConcurrencyKey
from tanuki.schema.turn import SILENT_REPLY
from tanuki.tools.base import ToolContext

NOT_READY_DELAY = timedelta(seconds=30)
EMPTY_REPLY = "the bot returned an empty reply"


def _turn_keys(event: BotTurnRequested) -> list[ConcurrencyKey]:
    return [
        ConcurrencyKey(key=f"conversation:{event.bot_id}:{event.conversation_key}", limit=1),
        ConcurrencyKey(key=f"bot:{event.bot_id}", limit=event.max_concurrency),
    ]


class TurnsPlugin(Plugin, SubscriptionRunProtocol):
    name: ClassVar[str] = "turns"
    events: ClassVar[tuple[type[Event], ...]] = (
        BotTurnRequested,
        BotTurnCompleted,
        BotTurnSkipped,
        BotTurnFailed,
    )

    @override
    async def request_turn(self, subscription_id: UUID, event: Event, context: HookContext) -> None:
        if not isinstance(event, Conversational):
            raise Fail(reason=f"{event.type} can't start a turn")

        if not await subscriptions.exists_subscription(db=context.db, subscription_id=subscription_id):
            return

        subscription = await subscriptions.get_subscription(db=context.db, subscription_id=subscription_id)
        bot = await build_bot_service(db=context.db, runtime=self.runtime, events=context).find_bot(
            bot_id=subscription.bot_id
        )
        origin_plugin = self.runtime.plugin_registry.owner(event_type=event.type)

        if bot is None or origin_plugin is None:
            return

        await context.emit(
            event=BotTurnRequested(
                bot_id=bot.id,
                origin_event_id=event.id,
                origin_plugin=origin_plugin,
                conversation_key=event.conversation_key,
                delivery=subscription.delivery,
                subscription_id=subscription.id,
                actor_id=event.actor_id,
                memory_actor_id=event.memory_actor_id,
                instruction=subscription.instruction,
                max_concurrency=bot.config.max_concurrency or self.runtime.settings.default_bot_concurrency,
            ),
        )

    @hook(BotTurnRequested, keys=_turn_keys)
    async def run_turn(self, event: BotTurnRequested, context: HookContext) -> None:
        conversation = build_conversation(db=context.db, runtime=self.runtime, events=context)
        bot = await conversation.registry.find_bot(bot_id=event.bot_id)
        origin = await context.events.get_event(db=context.db, event_id=event.origin_event_id)
        source = self.runtime.plugin_registry.turn_source(name=event.origin_plugin)
        hop_limit = self.runtime.settings.hop_limit

        if bot is None:
            await self._skip(event=event, context=context, reason=TurnSkipReason.BOT_MISSING)
            return

        if origin is None or source is None:
            raise Fail(reason="the event that started this turn is gone")

        if origin.hops >= hop_limit:
            await self._skip(event=event, context=context, reason=TurnSkipReason.HOP_LIMIT)
            return

        try:
            await conversation.registry.ensure_ready(bot=bot)
            turn = await source.compose_turn(db=context.db, event=origin, bot=bot)
            reply = await conversation.take_turn(
                context=ToolContext(
                    bot=bot,
                    session_id=_session_id(
                        plugin=event.origin_plugin, bot_id=bot.id, key=event.conversation_key
                    ),
                    actor_id=event.actor_id,
                    memory_actor_id=event.memory_actor_id,
                    origin=origin,
                    origin_plugin=event.origin_plugin,
                    connected=await conversation.subscriptions.connected_plugins(bot=bot),
                    events=context,
                ),
                system_context=render(
                    template=TURN_CONTEXT_TEMPLATE,
                    source_context=turn.context,
                    instruction=event.instruction,
                    hops=origin.hops,
                    hop_limit=hop_limit,
                    silent_reply=SILENT_REPLY,
                ),
                text=turn.text,
            )
        except BotNotReadyError as error:
            await self._retry_or_fail(
                event=event, context=context, reason=error.detail, delay=NOT_READY_DELAY
            )
            return
        except TanukiError as error:
            await self._retry_or_fail(event=event, context=context, reason=str(error), delay=None)
            return

        if not reply.silent and not reply.text.strip():
            await self._retry_or_fail(event=event, context=context, reason=EMPTY_REPLY, delay=None)
            return

        await context.emit(
            event=BotTurnCompleted(
                bot_id=event.bot_id,
                origin_event_id=event.origin_event_id,
                origin_plugin=event.origin_plugin,
                conversation_key=event.conversation_key,
                delivery=event.delivery,
                text=reply.text,
                silent=reply.silent,
                hops=origin.hops + 1,
            ),
        )

    async def _skip(self, event: BotTurnRequested, context: HookContext, reason: TurnSkipReason) -> None:
        await context.emit(
            event=BotTurnSkipped(
                bot_id=event.bot_id,
                origin_event_id=event.origin_event_id,
                origin_plugin=event.origin_plugin,
                conversation_key=event.conversation_key,
                delivery=event.delivery,
                reason=reason,
            ),
        )

    async def _retry_or_fail(
        self, event: BotTurnRequested, context: HookContext, reason: str, delay: timedelta | None
    ) -> None:
        if not context.final_attempt:
            raise Retry(reason=reason, at=None if delay is None else utc_now() + delay)

        await context.emit(
            event=BotTurnFailed(
                bot_id=event.bot_id,
                origin_event_id=event.origin_event_id,
                origin_plugin=event.origin_plugin,
                conversation_key=event.conversation_key,
                delivery=event.delivery,
                reason=reason,
            ),
        )


def _session_id(plugin: str, bot_id: UUID, key: str) -> str:
    digest = hashlib.sha256(key.encode()).hexdigest()[:24]
    return f"{plugin}-{bot_id.hex}-{digest}"
