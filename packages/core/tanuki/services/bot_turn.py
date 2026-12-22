import asyncio
from collections.abc import Sequence
from pathlib import Path

from opentelemetry.trace import StatusCode
from pydantic import ValidationError
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.bot import StructuredOutputError
from tanuki.errors.control import ApprovalPendingError
from tanuki.errors.session import SessionConflictError, SessionHarnessConflictError
from tanuki.lib.engine.checkpoints import Journal
from tanuki.lib.policy.control import TurnControl
from tanuki.lib.prompts import BOT_TEMPLATE, render
from tanuki.lib.skills import SKILL_NAMES
from tanuki.lib.tracing import tracer
from tanuki.lib.turns.harness import HarnessTurn
from tanuki.lib.turns.model_catalog import ModelCatalog
from tanuki.lib.turns.steering import Steer, checkpoint_steering
from tanuki.lib.turns.usage import attempt_counter, attributes_for, record_turn
from tanuki.models.session import BotSession
from tanuki.proto import BotSkillProtocol, ConnectionResolverProtocol
from tanuki.queries import session as sessions
from tanuki.schema.harness import HarnessResult, HarnessState
from tanuki.schema.turn import TurnInput, TurnReply, parse_turn_reply
from tanuki.tools.base import ToolContext
from tanuki.tools.turn import TurnTools

HUMANIZER = "humanizer"


class BotTurnService:
    def __init__(
        self,
        *,
        db: AsyncSession,
        tools: TurnTools,
        skill_directories: Sequence[Path],
        models: ModelCatalog,
        connections: ConnectionResolverProtocol,
        skills: BotSkillProtocol,
        turn_timeout: float,
        request_limit: int,
    ) -> None:
        self.db = db
        self.tools = tools
        self.skill_directories = skill_directories
        self.models = models
        self.connections = connections
        self.skills = skills
        self.turn_timeout = turn_timeout
        self.request_limit = request_limit

    async def take_isolated_turn(
        self, context: ToolContext, turn: TurnInput, journal: Journal, control: TurnControl
    ) -> TurnReply:
        result = await _dispatch(
            turn=HarnessTurn(
                context=context,
                model=self.models.get(model_id=turn.model_id or context.bot.model_id),
                instructions=turn.context,
                text=turn.text,
                journal=journal,
                control=control,
                timeout=self.turn_timeout,
                request_limit=1,
                isolated=True,
                output_type=turn.output_type,
            )
        )
        return parse_turn_reply(text=result.output, usage=result.usage)

    async def take_turn(
        self, *, context: ToolContext, turn: TurnInput, journal: Journal, control: TurnControl, steer: Steer
    ) -> TurnReply:
        bot = context.bot
        model = self.models.get(model_id=bot.model_id)
        session = await self._open_session(context=context)

        if session.context is not None and (
            session.context.runtime != model.runtime.name
            or session.context.harness != model.runtime.worker_harness
        ):
            raise SessionHarnessConflictError()

        connected = await self.connections.unsealed(bot=bot)
        library = await self.skills.library(bot=bot)

        async with self.tools.open(context=context, connected=connected) as opened:
            request = HarnessTurn(
                context=context,
                model=model,
                instructions=render(
                    template=BOT_TEMPLATE,
                    bot=bot,
                    context=turn.context,
                    humanizer=HUMANIZER if HUMANIZER in SKILL_NAMES else None,
                    plugins=[item.instructions for item in opened.turns if item.instructions is not None],
                ),
                text=turn.text,
                journal=journal,
                control=control,
                timeout=self.turn_timeout,
                request_limit=self.request_limit,
                steer=checkpoint_steering(steer=steer, journal=journal, participants=context.participants),
                state=session.context.payload if session.context else None,
                tools=tuple(opened.tools.values()),
                skills=[*self.skill_directories, *(path for item in opened.turns for path in item.skills)],
                libraries=[
                    source
                    for source in [*(item.skill_library for item in opened.turns), library]
                    if source is not None
                ],
                prepare=[item.prepare for item in opened.turns if item.prepare is not None],
            )

            await journal.commit()
            result = await _dispatch(turn=request)
            await sessions.update_session(
                db=self.db,
                session=session,
                context=HarnessState(
                    runtime=model.runtime.name, harness=model.runtime.worker_harness, payload=result.state
                ),
            )

            for item in opened.turns:
                item.messages = result.messages

        return parse_turn_reply(text=result.output, usage=result.usage)

    async def _open_session(self, context: ToolContext) -> BotSession:
        session = await sessions.find_session(db=self.db, session_id=context.session_id)

        if session is None:
            return await sessions.create_session(
                db=self.db,
                session_id=context.session_id,
                bot_id=context.bot.id,
                memory_actor_id=context.memory_actor_id,
            )

        if session.bot_id != context.bot.id or session.memory_actor_id != context.memory_actor_id:
            raise SessionConflictError(session_id=context.session_id)

        return session


async def _dispatch(turn: HarnessTurn) -> HarnessResult:
    attributes = attributes_for(turn=turn)
    result = None
    outcome = "failed"

    with tracer.start_as_current_span(
        name="tanuki.harness.run",
        attributes=attributes,
        record_exception=False,
        set_status_on_exception=False,
    ) as span:
        try:
            result = await turn.model.runtime.dispatch(turn=turn)
            turn.journal.check_replay()
            _validate(turn=turn, result=result)
            outcome = "completed"
            return result
        except ApprovalPendingError:
            outcome = "waiting_for_approval"
            raise
        except asyncio.CancelledError:
            outcome = "cancelled"
            raise
        finally:
            if outcome == "failed":
                span.set_status(status=StatusCode.ERROR)

            span.set_attribute("tanuki.outcome", outcome)
            attempt_counter.add(amount=1, attributes={**attributes, "tanuki.outcome": outcome})
            record_turn(turn=turn, result=result, attributes=attributes)


def _validate(turn: HarnessTurn, result: HarnessResult) -> None:
    if turn.output_type is None:
        return

    try:
        turn.output_type.model_validate_json(json_data=result.output)
    except ValidationError as error:
        raise StructuredOutputError(usage=result.usage) from error
