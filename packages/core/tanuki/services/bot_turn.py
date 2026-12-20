from collections.abc import Sequence
from pathlib import Path
from typing import override

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.session import SessionConflictError, SessionHarnessConflictError
from tanuki.lib.checkpoints import TurnJournal
from tanuki.lib.harness import HarnessTurn
from tanuki.lib.model_catalog import ModelCatalog
from tanuki.lib.prompts import BOT_TEMPLATE, render
from tanuki.lib.skills import SKILL_NAMES
from tanuki.lib.steering import Steer, checkpoint_steering
from tanuki.lib.usage import dispatch_turn
from tanuki.models.session import BotSession
from tanuki.proto import (
    BotAccessProtocol,
    BotSkillProtocol,
    BotTurnProtocol,
    ConnectionResolverProtocol,
    TurnPluginsProtocol,
)
from tanuki.queries import control
from tanuki.queries import session as sessions
from tanuki.schema.control import ControlUpdate
from tanuki.schema.events.base import Conversational
from tanuki.schema.harness import HarnessState
from tanuki.schema.turn import TurnReply, parse_turn_reply
from tanuki.tools.base import Tool, ToolContext
from tanuki.tools.toolbox import ToolRegistry


class BotTurnService(BotTurnProtocol):
    def __init__(
        self,
        *,
        db: AsyncSession,
        tools: list[Tool],
        access: BotAccessProtocol,
        skill_directories: Sequence[Path],
        models: ModelCatalog,
        plugins: TurnPluginsProtocol,
        connections: ConnectionResolverProtocol,
        skills: BotSkillProtocol,
        turn_timeout: float,
        request_limit: int,
    ) -> None:
        self.db = db
        self.tools = tools
        self.access = access
        self.skill_directories = skill_directories
        self.models = models
        self.plugins = plugins
        self.connections = connections
        self.skills = skills
        self.turn_timeout = turn_timeout
        self.request_limit = request_limit

    @override
    async def take_turn(
        self, context: ToolContext, system_context: str | None, text: str, steer: Steer, journal: TurnJournal
    ) -> TurnReply:
        origin = context.origin
        if isinstance(origin, Conversational) and origin.isolated:
            model = self.models.get(model_id=origin.isolated_model_id or context.bot.model_id)
            result = await dispatch_turn(
                turn=HarnessTurn(
                    context=context,
                    model=model,
                    instructions=system_context or "",
                    text=text,
                    journal=journal,
                    timeout=self.turn_timeout,
                    request_limit=1,
                    isolated=True,
                    output_type=origin.isolated_output_type,
                )
            )
            return parse_turn_reply(text=result.output, usage=result.usage)

        bot = context.bot
        model = self.models.get(model_id=bot.model_id)
        session = await self._open_session(context=context)
        if session.context is not None and (
            session.context.runtime != model.runtime.name
            or session.context.harness != model.runtime.worker_harness
        ):
            raise SessionHarnessConflictError()

        connected = await self.connections.unsealed(bot=bot)
        library = await self.skills.workspace(bot=bot)

        async with self.plugins.open_turn(db=self.db, context=context, connected=connected) as (
            plugins,
            turns,
        ):
            instructions = render(
                template=BOT_TEMPLATE,
                bot=bot,
                context=system_context,
                humanizer="humanizer" if "humanizer" in SKILL_NAMES else None,
                plugins=[turn.instructions for turn in turns if turn.instructions is not None],
            )
            policy = await control.find_control(db=self.db, bot_id=bot.id)
            available = await ToolRegistry(context=context, access=self.access).bind(
                connected=connected,
                tools=self.tools,
                plugins=plugins,
                turns=turns,
                policy=ControlUpdate.model_validate(policy, from_attributes=True)
                if policy
                else ControlUpdate(),
            )
            request = HarnessTurn(
                context=context,
                model=model,
                instructions=instructions,
                text=text,
                journal=journal,
                timeout=self.turn_timeout,
                request_limit=self.request_limit,
                steer=checkpoint_steering(steer=steer, journal=journal, participants=context.participants),
                state=session.context.payload if session.context else None,
                tools=tuple(available.values()),
                skills=[*self.skill_directories, *(skill for turn in turns for skill in turn.skills)],
                libraries=[
                    source
                    for source in [*(turn.skill_library for turn in turns), library]
                    if source is not None
                ],
            )

            await journal.commit()
            result = await dispatch_turn(turn=request)
            await sessions.update_session(
                db=self.db,
                session=session,
                context=HarnessState(
                    runtime=model.runtime.name, harness=model.runtime.worker_harness, payload=result.state
                ),
            )

            for turn in turns:
                turn.messages = result.messages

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
