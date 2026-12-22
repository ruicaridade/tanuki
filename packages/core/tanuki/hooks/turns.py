import hashlib
from typing import ClassVar

from tanuki.errors.bot import BotTurnError, StructuredOutputError
from tanuki.errors.control import ControlStoppedError
from tanuki.lib.dependencies import BotRegistryDep, BotTurnDep, SubscriptionDep, TurnInputDep, TurnSteeringDep
from tanuki.lib.engine.hooks import HookContext, Hooks, hook
from tanuki.lib.policy.control import TurnControl
from tanuki.lib.turns.participants import Participants
from tanuki.lib.turns.workspace import TurnWorkspace
from tanuki.models.bot import Bot
from tanuki.schema.events.api import ApiMessageReceived
from tanuki.schema.events.bot import TURN_OUTCOMES, BotTurnRequested, TurnSkipReason
from tanuki.schema.events.control import ApprovalDecided
from tanuki.schema.events.tanuki import HookFailed
from tanuki.tools.base import ToolContext
from tanuki_protocol.runtime import FILE_TOOLS

API_ORIGIN = "api"
BACKGROUND_PRIORITY = 10
EMPTY_REPLY = "the bot returned an empty reply"
ORIGIN_MISSING = "the event that started this turn is gone"
TURN_INCOMPLETE = "Something went wrong on my side"
OUTCOME_UNCERTAIN = "An action may already have gone through, so please check before asking again"


class TurnHooks(Hooks):
    name: ClassVar[str] = "turns"

    @hook(
        BotTurnRequested,
        name="run_turn",
        checkpointed=True,
        silent_failure=True,
        partition=lambda event: event.partition,
        priority=lambda event: BACKGROUND_PRIORITY if event.background else None,
    )
    async def run_turn(
        self,
        event: BotTurnRequested,
        context: HookContext,
        *,
        bots: BotRegistryDep,
        turns: BotTurnDep,
        inputs: TurnInputDep,
        steering: TurnSteeringDep,
        subscriptions: SubscriptionDep,
    ) -> None:
        if await context.store.exists_caused(db=context.db, causation_id=event.id, event_types=TURN_OUTCOMES):
            return

        bot = await bots.find_bot(bot_id=event.bot_id)
        origin = await context.store.get_event(db=context.db, event_id=event.origin_event_id)

        if bot is None:
            await context.events.emit(event=event.skipped(reason=TurnSkipReason.BOT_MISSING))
            return

        if origin is None:
            await context.events.emit(
                event=event.failed(reason=ORIGIN_MISSING, speaker_user_id=event.initiator_user_id)
            )
            return

        if origin.hops >= self.tanuki.settings.hop_limit:
            await context.events.emit(event=event.skipped(reason=TurnSkipReason.HOP_LIMIT))
            return

        turn = await inputs.compose(request=event, origin=origin, bot=bot)

        if turn is None:
            await context.events.emit(event=event.skipped(reason=TurnSkipReason.ACCESS_DENIED))
            return

        tools = ToolContext(
            bot=bot,
            session_id=_session_id(request=event),
            actor_id=event.actor_id,
            memory_actor_id=event.memory_actor_id,
            initiator_user_id=event.initiator_user_id,
            participants=Participants(event.initiator_user_id),
            origin=None if isinstance(origin, ApiMessageReceived) else origin,
            origin_plugin=event.origin_plugin,
            connected=await subscriptions.connected_plugins(bot=bot),
            events=context.events,
            workspace=None if event.isolated else _workspace(bot=bot),
        )
        control = TurnControl(db=context.db, events=context.events, request=event)

        try:
            await control.check()

            if event.isolated:
                reply = await turns.take_isolated_turn(
                    context=tools, turn=turn, journal=context.checkpoints, control=control
                )
            else:
                reply = await turns.take_turn(
                    context=tools,
                    turn=turn,
                    journal=context.checkpoints,
                    control=control,
                    steer=steering.follow(
                        running=event, origin=origin, bot=bot, participants=tools.participants
                    ),
                )

            await control.check()
        except (ControlStoppedError, StructuredOutputError) as error:
            await context.events.emit(
                event=event.failed(
                    reason=str(error),
                    speaker_user_id=tools.speaker_user_id,
                    usage=error.usage if isinstance(error, StructuredOutputError) else None,
                )
            )
            return

        if not reply.silent and not reply.text.strip():
            raise BotTurnError(reason=EMPTY_REPLY)

        await context.events.emit(
            event=event.completed(
                reply=reply,
                speaker_user_id=tools.speaker_user_id,
                hops=origin.hops + int(origin.counts_as_hop),
            )
        )

    @hook(ApprovalDecided, name="resume_approval")
    async def resume_approval(self, event: ApprovalDecided, context: HookContext) -> None:
        await context.store.resume(
            workflow_id=event.workflow_id, topic=str(event.approval_id), key=str(event.id)
        )

    @hook(HookFailed, name="report_failed_turn", when=lambda event: event.hook == "turns.run_turn")
    async def report_failed_turn(self, event: HookFailed, context: HookContext) -> None:
        if await context.store.exists_caused(
            db=context.db, causation_id=event.event_id, event_types=TURN_OUTCOMES
        ):
            return

        request = await context.store.get_event(db=context.db, event_id=event.event_id)

        if isinstance(request, BotTurnRequested):
            await context.events.emit(
                event=request.failed(
                    reason=TURN_INCOMPLETE if event.operation is None else OUTCOME_UNCERTAIN,
                    speaker_user_id=None,
                )
            )


def _workspace(bot: Bot) -> TurnWorkspace | None:
    return TurnWorkspace() if FILE_TOOLS.intersection(bot.config.builtin_tools) else None


def _session_id(request: BotTurnRequested) -> str:
    digest = hashlib.sha256(request.conversation_key.encode()).hexdigest()[:24]
    return f"{request.origin_plugin or API_ORIGIN}-{request.bot_id.hex}-{digest}"
