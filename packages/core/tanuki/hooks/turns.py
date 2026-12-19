import hashlib
from typing import ClassVar
from uuid import UUID

from tanuki.errors.bot import BotTurnError, StructuredOutputError
from tanuki.errors.control import ControlStoppedError
from tanuki.lib.control import TurnControl
from tanuki.lib.dependencies import (
    AccessDep,
    BotRegistryDep,
    BotTurnDep,
    IdentityDep,
    SubscriptionDep,
    TurnHistoryDep,
)
from tanuki.lib.hooks import HookContext, Hooks, hook
from tanuki.lib.plugin import TurnSource
from tanuki.lib.prompts import TURN_CONTEXT_TEMPLATE, render
from tanuki.lib.queue import turn_partition
from tanuki.models.bot import Bot
from tanuki.models.subscription import Subscription
from tanuki.proto import BotAccessProtocol, IdentityProtocol, TurnHistoryProtocol
from tanuki.queries import event as records
from tanuki.queries import subscription as subscription_queries
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.events.api import ApiMessageReceived
from tanuki.schema.events.base import Conversational, Event
from tanuki.schema.events.bot import (
    TURN_OUTCOMES,
    BotTurnCompleted,
    BotTurnFailed,
    BotTurnRequested,
    BotTurnSkipped,
    TurnDelivery,
    TurnSkipReason,
)
from tanuki.schema.events.control import ApprovalDecided
from tanuki.schema.turn import SILENT_REPLY, TurnInput, TurnUsage
from tanuki.tools.base import ToolContext

EMPTY_REPLY = "the bot returned an empty reply"
ORIGIN_MISSING = "the event that started this turn is gone"
PLUGIN_MISSING = "the plugin that started this turn is gone"
API_ORIGIN = "api"


def _conversation(event: BotTurnRequested) -> str:
    if event.isolated:
        return f"isolated:{event.bot_id}"
    return turn_partition(bot_id=event.bot_id, conversation_key=event.conversation_key)


class TurnHooks(Hooks):
    name: ClassVar[str] = "turns"

    @hook(ApprovalDecided, name="resume_approval")
    async def resume_approval(self, event: ApprovalDecided, context: HookContext) -> None:
        await context.store.queue.client.send_async(
            destination_id=event.workflow_id,
            message=str(event.approval_id),
            topic=str(event.approval_id),
            idempotency_key=str(event.id),
        )

    async def request_turn(
        self,
        subscription_id: UUID,
        event: Event,
        context: HookContext,
        *,
        bots: BotRegistryDep,
        identities: IdentityDep,
        access: AccessDep,
    ) -> None:
        if not isinstance(event, Conversational):
            return

        subscription = await subscription_queries.find_subscription(
            db=context.db, subscription_id=subscription_id
        )

        if subscription is None:
            return

        if subscription.filter.in_conversation and not await records.exists_bot_turn(
            db=context.db,
            event_type=BotTurnRequested.type,
            bot_id=subscription.bot_id,
            conversation_key=event.conversation_key,
        ):
            return

        bot = await bots.find_bot(bot_id=subscription.bot_id)
        origin_plugin = self.runtime.plugin_registry.owner(event_type=event.type)
        source = self._source(plugin=origin_plugin)

        if bot is None or origin_plugin is None or source is None:
            return

        initiator_user_id = await self._initiator(
            source=source, event=event, context=context, identities=identities
        )

        if not await self._may_start(
            bot=bot, subscription=subscription, initiator_user_id=initiator_user_id, access=access
        ):
            await self._deny(
                bot=bot,
                event=event,
                origin_plugin=origin_plugin,
                subscription=subscription,
                initiator_user_id=initiator_user_id,
                context=context,
                access=access,
            )
            return

        await context.events.emit(
            event=BotTurnRequested(
                bot_id=bot.id,
                origin_event_id=event.id,
                origin_plugin=origin_plugin,
                background=event.background,
                isolated=event.isolated,
                conversation_key=event.conversation_key,
                delivery=subscription.delivery,
                initiator_user_id=initiator_user_id,
                subscription_id=subscription.id,
                actor_id=event.actor_id,
                memory_actor_id=event.memory_actor_id,
                instruction=subscription.instruction,
            ),
        )

    @hook(BotTurnRequested, name="run_turn", partition=_conversation)
    async def run_turn(
        self,
        event: BotTurnRequested,
        context: HookContext,
        *,
        bots: BotRegistryDep,
        turns: BotTurnDep,
        subscriptions: SubscriptionDep,
        history: TurnHistoryDep,
    ) -> None:
        if await context.store.exists_caused(db=context.db, causation_id=event.id, event_types=TURN_OUTCOMES):
            return

        if context.journal is None:
            raise BotTurnError(reason="turn journal unavailable")

        bot = await bots.find_bot(bot_id=event.bot_id)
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
                history=history,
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
            connected=await subscriptions.connected_plugins(bot=bot),
            events=context.events,
        )

        composed = await self._compose(event=event, origin=origin, bot=bot, context=context)

        if composed is None:
            await self._skip(event=event, context=context, reason=TurnSkipReason.ACCESS_DENIED)
            return

        system_context, text = composed
        guard = TurnControl(db=context.db, events=context.events, request=event)
        context.journal.control = guard
        try:
            await guard.check()
            reply = await turns.take_turn(
                context=tools, system_context=system_context, text=text, steer=steer, journal=context.journal
            )
            await guard.check()
        except (ControlStoppedError, StructuredOutputError) as error:
            await self._fail(
                event=event,
                context=context,
                reason=str(error),
                speaker_user_id=tools.speaker_user_id,
                usage=error.usage if isinstance(error, StructuredOutputError) else None,
            )
            return

        if not reply.silent and not reply.text.strip():
            raise BotTurnError(reason=EMPTY_REPLY)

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
                hops=origin.hops + int(origin.counts_as_hop),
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
        history: TurnHistoryProtocol,
    ) -> list[str]:
        texts: list[str] = []

        for request in await history.list_pending_turns(request=event):
            follow_up = await context.store.get_event(db=context.db, event_id=request.origin_event_id)

            if request.id in declined:
                break

            if follow_up is None:
                continue

            if not _steers(running=event, origin=origin, request=request, follow_up=follow_up):
                declined.add(request.id)
                break

            turn = await self._input(event=request, origin=follow_up, bot=bot, context=context)

            if turn is None or not turn.steerable:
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
    ) -> TurnInput | None:
        source = self._source(plugin=event.origin_plugin)
        if source is None and isinstance(origin, Conversational):
            source = self._source(plugin=self.runtime.plugin_registry.owner(event_type=origin.type))

        if isinstance(origin, ApiMessageReceived):
            return TurnInput(context="", text=origin.text)

        if source is None:
            raise BotTurnError(reason=PLUGIN_MISSING)

        if isinstance(origin, Conversational) and origin.subscription_ids is not None:
            if event.subscription_id is None or event.subscription_id not in origin.subscription_ids:
                return None

            origin = origin.model_copy(update={"subscription_ids": frozenset({event.subscription_id})})

        return await source.compose_turn(db=context.db, event=origin, bot=bot)

    async def _compose(
        self, event: BotTurnRequested, origin: Event, bot: Bot, context: HookContext
    ) -> tuple[str | None, str] | None:
        turn = await self._input(event=event, origin=origin, bot=bot, context=context)

        if turn is None:
            return None

        if isinstance(origin, ApiMessageReceived):
            return None, turn.text

        if isinstance(origin, Conversational) and origin.isolated:
            return event.instruction or turn.context, turn.text

        system_context = render(
            template=TURN_CONTEXT_TEMPLATE,
            source_context=turn.context,
            deliver_reply=event.delivery is TurnDelivery.ORIGIN,
            instruction=event.instruction,
            hops=origin.hops,
            hop_limit=self.runtime.settings.hop_limit,
            silent_reply=SILENT_REPLY,
        )
        return system_context, turn.text

    def _source(self, plugin: str | None) -> TurnSource | None:
        return None if plugin is None else self.runtime.plugin_registry.turn_source(name=plugin)

    async def _initiator(
        self, source: TurnSource, event: Conversational, context: HookContext, identities: IdentityProtocol
    ) -> UUID | None:
        found = await source.initiator(db=context.db, event=event)

        if found is None:
            return None

        if found.identity is None:
            return found.user_id

        linked = await identities.resolve(identity=found.identity)
        return linked.id

    async def _may_start(
        self,
        bot: Bot,
        subscription: Subscription,
        initiator_user_id: UUID | None,
        access: BotAccessProtocol,
    ) -> bool:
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
        access: BotAccessProtocol,
    ) -> None:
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
        usage: TurnUsage | None = None,
    ) -> None:
        await context.events.emit(
            event=BotTurnFailed(
                usage=usage,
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
