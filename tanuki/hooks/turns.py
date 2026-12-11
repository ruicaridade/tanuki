import hashlib
from typing import ClassVar
from uuid import UUID

from tanuki.errors.bot import BotTurnError
from tanuki.lib.dependencies import build_access, build_bot_service, build_conversation, build_identities
from tanuki.lib.hooks import HookContext, Hooks, hook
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
from tanuki.schema.turn import SILENT_REPLY, TurnInput
from tanuki.services.events import TURN_OUTCOMES
from tanuki.tools.base import ToolContext

EMPTY_REPLY = "the bot returned an empty reply"
ORIGIN_MISSING = "the event that started this turn is gone"
PLUGIN_MISSING = "the plugin that started this turn is gone"
API_ORIGIN = "api"


def _conversation(event: BotTurnRequested) -> str:
    return f"{event.bot_id}:{event.conversation_key}"


class TurnHooks(Hooks):
    name: ClassVar[str] = "turns"

    async def request_turn(self, subscription_id: UUID, event: Event, context: HookContext) -> None:
        if not isinstance(event, Conversational):
            return

        if not await subscriptions.exists_subscription(db=context.db, subscription_id=subscription_id):
            return

        subscription = await subscriptions.get_subscription(db=context.db, subscription_id=subscription_id)
        bot = await build_bot_service(db=context.db, runtime=self.runtime, events=context.events).find_bot(
            bot_id=subscription.bot_id
        )
        origin_plugin = self.runtime.plugin_registry.owner(event_type=event.type)
        source = self._source(plugin=origin_plugin)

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
            ),
        )

    @hook(BotTurnRequested, partition=_conversation)
    async def run_turn(self, event: BotTurnRequested, context: HookContext) -> None:
        if await context.store.exists_caused(db=context.db, causation_id=event.id, event_types=TURN_OUTCOMES):
            return

        conversation = build_conversation(db=context.db, runtime=self.runtime, events=context.events)
        bot = await build_bot_service(db=context.db, runtime=self.runtime, events=context.events).find_bot(
            bot_id=event.bot_id
        )
        origin = await context.store.get_event(db=context.db, event_id=event.origin_event_id)

        if bot is None:
            await self._skip(event=event, context=context, reason=TurnSkipReason.BOT_MISSING)
            return

        if origin is None:
            await self._fail(
                event=event,
                context=context,
                reason=ORIGIN_MISSING,
                speaker_user_id=event.initiator_user_id,
            )
            return

        if origin.hops >= self.runtime.settings.hop_limit:
            await self._skip(event=event, context=context, reason=TurnSkipReason.HOP_LIMIT)
            return

        participants: list[UUID | None] = [event.initiator_user_id]
        declined: set[UUID] = set()

        async def steer() -> list[str]:
            return await self._steer(
                event=event,
                origin=origin,
                bot=bot,
                context=context,
                participants=participants,
                declined=declined,
            )

        tools = ToolContext(
            bot=bot,
            session_id=_session_id(
                plugin=event.origin_plugin or API_ORIGIN, bot_id=bot.id, key=event.conversation_key
            ),
            actor_id=event.actor_id,
            memory_actor_id=event.memory_actor_id,
            initiator_user_id=event.initiator_user_id,
            participants=participants,
            origin=None if isinstance(origin, ApiMessageReceived) else origin,
            origin_plugin=event.origin_plugin,
            connected=await conversation.subscriptions.connected_plugins(bot=bot),
            events=context.events,
        )

        try:
            async with context.db.begin_nested():
                system_context, text = await self._compose(
                    event=event, origin=origin, bot=bot, context=context
                )
                reply = await conversation.take_turn(
                    context=tools,
                    system_context=system_context,
                    text=text,
                    steer=steer,
                )

                if not reply.silent and not reply.text.strip():
                    raise BotTurnError(reason=EMPTY_REPLY, acted=reply.usage.tool_calls > 0)
        except Exception as error:
            if not context.final_attempt and not (isinstance(error, BotTurnError) and error.acted):
                raise

            await self._fail(
                event=event,
                context=context,
                reason=str(error) or type(error).__name__,
                speaker_user_id=tools.speaker_user_id,
            )
            return

        await context.events.emit(
            event=BotTurnCompleted(
                key=f"{BotTurnCompleted.type}:{event.id}",
                bot_id=event.bot_id,
                origin_event_id=event.origin_event_id,
                origin_plugin=event.origin_plugin,
                conversation_key=event.conversation_key,
                delivery=event.delivery,
                initiator_user_id=tools.speaker_user_id,
                text=reply.text,
                silent=reply.silent,
                usage=reply.usage,
                hops=origin.hops + 1,
            ),
        )

    async def _steer(
        self,
        *,
        event: BotTurnRequested,
        origin: Event,
        bot: Bot,
        context: HookContext,
        participants: list[UUID | None],
        declined: set[UUID],
    ) -> list[str]:
        texts: list[str] = []

        for request in await context.store.list_pending_turns(db=context.db, request=event):
            follow_up = await context.store.get_event(db=context.db, event_id=request.origin_event_id)

            if request.id in declined:
                break

            if follow_up is None:
                continue

            if not _steers(running=event, origin=origin, request=request, follow_up=follow_up):
                declined.add(request.id)
                break

            turn = await self._input(event=request, origin=follow_up, bot=bot, context=context)

            if not turn.steerable:
                declined.add(request.id)
                break

            texts.append(turn.text)
            participants.append(request.initiator_user_id)
            await self._skip(
                event=request,
                context=context,
                reason=TurnSkipReason.ANSWERED,
                answered_by=event.origin_event_id,
            )

        return texts

    async def _input(
        self, event: BotTurnRequested, origin: Event, bot: Bot, context: HookContext
    ) -> TurnInput:
        source = self._source(plugin=event.origin_plugin)

        if isinstance(origin, ApiMessageReceived):
            return TurnInput(context="", text=origin.text)

        if source is None:
            raise BotTurnError(reason=PLUGIN_MISSING, acted=True)

        return await source.compose_turn(db=context.db, event=origin, bot=bot)

    async def _compose(
        self, event: BotTurnRequested, origin: Event, bot: Bot, context: HookContext
    ) -> tuple[str | None, str]:
        turn = await self._input(event=event, origin=origin, bot=bot, context=context)

        if isinstance(origin, ApiMessageReceived):
            return None, turn.text

        system_context = render(
            template=TURN_CONTEXT_TEMPLATE,
            source_context=turn.context,
            instruction=event.instruction,
            hops=origin.hops,
            hop_limit=self.runtime.settings.hop_limit,
            silent_reply=SILENT_REPLY,
        )
        return system_context, turn.text

    def _source(self, plugin: str | None) -> TurnSource | None:
        return None if plugin is None else self.runtime.plugin_registry.turn_source(name=plugin)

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

    async def _skip(
        self,
        event: BotTurnRequested,
        context: HookContext,
        reason: TurnSkipReason,
        answered_by: UUID | None = None,
    ) -> None:
        await context.events.emit(
            event=BotTurnSkipped(
                causation_id=event.id,
                correlation_id=event.chain_id,
                bot_id=event.bot_id,
                origin_event_id=event.origin_event_id,
                origin_plugin=event.origin_plugin,
                conversation_key=event.conversation_key,
                delivery=event.delivery,
                initiator_user_id=event.initiator_user_id,
                reason=reason,
                answered_by=answered_by,
            ),
        )

    async def _fail(
        self,
        event: BotTurnRequested,
        context: HookContext,
        reason: str,
        speaker_user_id: UUID | None,
    ) -> None:
        await context.events.emit(
            event=BotTurnFailed(
                key=f"{BotTurnFailed.type}:{event.id}",
                causation_id=event.id,
                correlation_id=event.chain_id,
                bot_id=event.bot_id,
                origin_event_id=event.origin_event_id,
                origin_plugin=event.origin_plugin,
                conversation_key=event.conversation_key,
                delivery=event.delivery,
                initiator_user_id=speaker_user_id,
                reason=reason,
            ),
        )


def _steers(running: BotTurnRequested, origin: Event, request: BotTurnRequested, follow_up: Event) -> bool:
    return (
        request.memory_actor_id == running.memory_actor_id
        and request.origin_plugin == running.origin_plugin
        and request.delivery == running.delivery
        and request.instruction == running.instruction
        and follow_up.hops <= origin.hops
    )


def _session_id(plugin: str, bot_id: UUID, key: str) -> str:
    digest = hashlib.sha256(key.encode()).hexdigest()[:24]
    return f"{plugin}-{bot_id.hex}-{digest}"
