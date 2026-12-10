import hashlib
from typing import ClassVar
from uuid import UUID

from tanuki.errors.bot import BotTurnError
from tanuki.lib.dependencies import build_access, build_bot_service, build_conversation, build_identities
from tanuki.lib.hooks import Fail, HookContext, Hooks, Retry, hook
from tanuki.lib.plugin import TurnSource
from tanuki.lib.prompts import TURN_CONTEXT_TEMPLATE, render
from tanuki.models.bot import Bot
from tanuki.models.subscription import Subscription
from tanuki.queries import subscription as subscriptions
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.events.api import ApiMessageReceived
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

EMPTY_REPLY = "the bot returned an empty reply"
API_ORIGIN = "api"


def _turn_keys(event: BotTurnRequested) -> list[ConcurrencyKey]:
    return [
        ConcurrencyKey(key=f"conversation:{event.bot_id}:{event.conversation_key}", limit=1),
        ConcurrencyKey(key=f"bot:{event.bot_id}", limit=event.max_concurrency),
    ]


class TurnHooks(Hooks):
    name: ClassVar[str] = "turns"

    async def request_turn(self, subscription_id: UUID, event: Event, context: HookContext) -> None:
        if not isinstance(event, Conversational):
            raise Fail(reason=f"{event.type} can't start a turn")

        if not await subscriptions.exists_subscription(db=context.db, subscription_id=subscription_id):
            return

        subscription = await subscriptions.get_subscription(db=context.db, subscription_id=subscription_id)
        bot = await build_bot_service(db=context.db, runtime=self.runtime, events=context.events).find_bot(
            bot_id=subscription.bot_id
        )
        origin_plugin = self.runtime.plugin_registry.owner(event_type=event.type)
        source = (
            None if origin_plugin is None else self.runtime.plugin_registry.turn_source(name=origin_plugin)
        )

        if bot is None or origin_plugin is None or source is None:
            return

        initiator_user_id = await self._initiator(source=source, event=event, context=context)

        if not await self._may_start(
            bot=bot, subscription=subscription, initiator_user_id=initiator_user_id, context=context
        ):
            await self._deny(
                bot=bot,
                event=event,
                origin_plugin=origin_plugin,
                subscription=subscription,
                initiator_user_id=initiator_user_id,
                context=context,
            )
            return

        await context.events.emit(
            event=BotTurnRequested(
                bot_id=bot.id,
                origin_event_id=event.id,
                origin_plugin=origin_plugin,
                conversation_key=event.conversation_key,
                delivery=subscription.delivery,
                initiator_user_id=initiator_user_id,
                subscription_id=subscription.id,
                actor_id=event.actor_id,
                memory_actor_id=event.memory_actor_id,
                instruction=subscription.instruction,
                max_concurrency=bot.config.max_concurrency or self.runtime.settings.default_bot_concurrency,
            ),
        )

    @hook(BotTurnRequested, keys=_turn_keys)
    async def run_turn(self, event: BotTurnRequested, context: HookContext) -> None:
        conversation = build_conversation(db=context.db, runtime=self.runtime, events=context.events)
        bot = await build_bot_service(db=context.db, runtime=self.runtime, events=context.events).find_bot(
            bot_id=event.bot_id
        )
        origin = await context.store.get_event(db=context.db, event_id=event.origin_event_id)
        source = (
            None
            if event.origin_plugin is None
            else self.runtime.plugin_registry.turn_source(name=event.origin_plugin)
        )
        hop_limit = self.runtime.settings.hop_limit

        if bot is None:
            await self._skip(event=event, context=context, reason=TurnSkipReason.BOT_MISSING)
            return

        if origin is None:
            raise Fail(reason="the event that started this turn is gone")

        if origin.hops >= hop_limit:
            await self._skip(event=event, context=context, reason=TurnSkipReason.HOP_LIMIT)
            return

        try:
            async with context.db.begin_nested():
                system_context, text = await self._compose(
                    event=event, origin=origin, source=source, bot=bot, context=context
                )
                reply = await conversation.take_turn(
                    context=ToolContext(
                        bot=bot,
                        session_id=_session_id(
                            plugin=event.origin_plugin or API_ORIGIN,
                            bot_id=bot.id,
                            key=event.conversation_key,
                        ),
                        actor_id=event.actor_id,
                        memory_actor_id=event.memory_actor_id,
                        initiator_user_id=event.initiator_user_id,
                        origin=None if isinstance(origin, ApiMessageReceived) else origin,
                        origin_plugin=event.origin_plugin,
                        connected=await conversation.subscriptions.connected_plugins(bot=bot),
                        events=context.events,
                    ),
                    system_context=system_context,
                    text=text,
                )

                if not reply.silent and not reply.text.strip():
                    raise BotTurnError(reason=EMPTY_REPLY, acted=reply.usage.tool_calls > 0)
        except Fail, Retry:
            raise
        except Exception as error:
            acted = isinstance(error, BotTurnError) and error.acted
            await self._retry_or_fail(event=event, context=context, reason=str(error), retryable=not acted)
            return

        await context.events.emit(
            event=BotTurnCompleted(
                key=f"{BotTurnCompleted.type}:{event.id}",
                bot_id=event.bot_id,
                origin_event_id=event.origin_event_id,
                origin_plugin=event.origin_plugin,
                conversation_key=event.conversation_key,
                delivery=event.delivery,
                initiator_user_id=event.initiator_user_id,
                text=reply.text,
                silent=reply.silent,
                usage=reply.usage,
                hops=origin.hops + 1,
            ),
        )

    async def _compose(
        self,
        event: BotTurnRequested,
        origin: Event,
        source: TurnSource | None,
        bot: Bot,
        context: HookContext,
    ) -> tuple[str | None, str]:
        if isinstance(origin, ApiMessageReceived):
            return None, origin.text

        if source is None:
            raise Fail(reason="the plugin that started this turn is gone")

        turn = await source.compose_turn(db=context.db, event=origin, bot=bot)
        system_context = render(
            template=TURN_CONTEXT_TEMPLATE,
            source_context=turn.context,
            instruction=event.instruction,
            hops=origin.hops,
            hop_limit=self.runtime.settings.hop_limit,
            silent_reply=SILENT_REPLY,
        )
        return system_context, turn.text

    async def _initiator(
        self, source: TurnSource, event: Conversational, context: HookContext
    ) -> UUID | None:
        found = await source.initiator(db=context.db, event=event)

        if found is None:
            return None

        if found.identity is None:
            return found.user_id

        linked = await build_identities(db=context.db, runtime=self.runtime, events=context.events).resolve(
            identity=found.identity
        )
        return linked.id

    async def _may_start(
        self,
        bot: Bot,
        subscription: Subscription,
        initiator_user_id: UUID | None,
        context: HookContext,
    ) -> bool:
        access = build_access(db=context.db, runtime=self.runtime, events=context.events)

        if await access.allows(bot=bot, user_id=initiator_user_id, level=BotAccessLevel.USE):
            return True

        if subscription.created_by_user_id is None:
            return False

        return await access.allows(
            bot=bot, user_id=subscription.created_by_user_id, level=BotAccessLevel.EDIT
        )

    async def _deny(
        self,
        *,
        bot: Bot,
        event: Conversational,
        origin_plugin: str,
        subscription: Subscription,
        initiator_user_id: UUID | None,
        context: HookContext,
    ) -> None:
        access = build_access(db=context.db, runtime=self.runtime, events=context.events)

        await context.events.emit(
            event=BotTurnSkipped(
                key=f"{BotTurnSkipped.type}:{TurnSkipReason.ACCESS_DENIED}:{event.id}:{bot.id}",
                bot_id=bot.id,
                origin_event_id=event.id,
                origin_plugin=origin_plugin,
                conversation_key=event.conversation_key,
                delivery=subscription.delivery,
                initiator_user_id=initiator_user_id,
                reason=TurnSkipReason.ACCESS_DENIED,
                owner_emails=await access.owner_emails(bot=bot),
            ),
        )

    async def _skip(self, event: BotTurnRequested, context: HookContext, reason: TurnSkipReason) -> None:
        await context.events.emit(
            event=BotTurnSkipped(
                bot_id=event.bot_id,
                origin_event_id=event.origin_event_id,
                origin_plugin=event.origin_plugin,
                conversation_key=event.conversation_key,
                delivery=event.delivery,
                initiator_user_id=event.initiator_user_id,
                reason=reason,
            ),
        )

    async def _retry_or_fail(
        self, event: BotTurnRequested, context: HookContext, reason: str, retryable: bool
    ) -> None:
        if retryable and not context.final_attempt:
            raise Retry(reason=reason)

        await context.events.emit(
            event=BotTurnFailed(
                key=f"{BotTurnFailed.type}:{event.id}",
                bot_id=event.bot_id,
                origin_event_id=event.origin_event_id,
                origin_plugin=event.origin_plugin,
                conversation_key=event.conversation_key,
                delivery=event.delivery,
                initiator_user_id=event.initiator_user_id,
                reason=reason,
            ),
        )


def _session_id(plugin: str, bot_id: UUID, key: str) -> str:
    digest = hashlib.sha256(key.encode()).hexdigest()[:24]
    return f"{plugin}-{bot_id.hex}-{digest}"
