from dataclasses import replace
from typing import override

from pydantic_ai import Agent
from pydantic_ai.exceptions import UnexpectedModelBehavior
from pydantic_ai.usage import UsageLimits
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.bot import StructuredOutputError
from tanuki.errors.session import SessionConflictError
from tanuki.lib.checkpoints import CheckpointModel, TurnJournal
from tanuki.lib.model_catalog import ModelCatalog
from tanuki.lib.models import BotModel
from tanuki.lib.steering import Steer
from tanuki.lib.usage import UsageMeter, record_usage
from tanuki.models.session import BotSession
from tanuki.proto import (
    AgentBuilderProtocol,
    BotSkillProtocol,
    BotTurnProtocol,
    ConnectionResolverProtocol,
    TurnPluginsProtocol,
    WorkspaceProtocol,
)
from tanuki.queries import session as sessions
from tanuki.schema.base import Schema
from tanuki.schema.events.base import Conversational
from tanuki.schema.turn import TurnReply, parse_turn_reply
from tanuki.tools.base import ToolContext


class BotTurnService(BotTurnProtocol):
    def __init__(
        self,
        *,
        db: AsyncSession,
        agents: AgentBuilderProtocol,
        models: ModelCatalog,
        workspace: WorkspaceProtocol,
        plugins: TurnPluginsProtocol,
        connections: ConnectionResolverProtocol,
        skills: BotSkillProtocol,
        turn_timeout: float,
        request_limit: int,
    ) -> None:
        self.db = db
        self.agents = agents
        self.models = models
        self.workspace = workspace
        self.plugins = plugins
        self.connections = connections
        self.skills = skills
        self.turn_timeout = turn_timeout
        self.request_limit = request_limit

    @override
    async def take_turn(
        self, context: ToolContext, system_context: str | None, text: str, steer: Steer, journal: TurnJournal
    ) -> TurnReply:
        model_id = context.bot.model_id
        if isinstance(context.origin, Conversational) and context.origin.isolated:
            model_id = context.origin.isolated_model_id or model_id
        selected = self.models.model(bot=context.bot, model_id=model_id)
        meter = UsageMeter(price=selected.price)
        live_usage = UsageMeter(price=selected.price)

        try:
            output = await self._run(
                context=context,
                system_context=system_context,
                text=text,
                steer=steer,
                selected=selected,
                meter=meter,
                live_usage=live_usage,
                journal=journal,
            )
        finally:
            record_usage(
                bot=context.bot, model_id=model_id, plugin=context.origin_plugin, usage=live_usage.usage()
            )

        return parse_turn_reply(text=output, usage=meter.usage())

    async def _run(
        self,
        *,
        context: ToolContext,
        system_context: str | None,
        text: str,
        steer: Steer,
        selected: BotModel,
        meter: UsageMeter,
        live_usage: UsageMeter,
        journal: TurnJournal,
    ) -> str:
        bot = context.bot
        if isinstance(context.origin, Conversational) and context.origin.isolated:
            output_type = context.origin.isolated_output_type
            isolated = Agent[None, str | Schema](
                output_type=output_type or str,
                retries=0,
                model=CheckpointModel(wrapped=selected.model, journal=journal, live_usage=live_usage),
                model_settings=selected.settings,
                instructions=system_context or "",
                capabilities=[meter],
            )
            try:
                response = await isolated.run(
                    user_prompt=text, usage_limits=UsageLimits(request_limit=1), timeout=self.turn_timeout
                )
            except UnexpectedModelBehavior as error:
                if output_type is None:
                    raise
                journal.check_replay()
                raise StructuredOutputError(usage=meter.usage()) from error
            journal.check_replay()
            return response.output if isinstance(response.output, str) else response.output.model_dump_json()

        session = await self._open_session(context=context)
        working = self.agents.needs_workspace(bot=bot)
        workspace = await self.workspace.attach(workspace_id=session.workspace_id) if working else None
        context = replace(context, workspace=workspace)

        async def save_workspace() -> None:
            if workspace is None:
                return

            identifier = self.workspace.workspace_id(backend=workspace)
            if identifier is not None and session.workspace_id != identifier:
                await sessions.update_workspace(db=self.db, session=session, workspace_id=identifier)

        journal.before_commit = save_workspace
        await save_workspace()

        connected = await self.connections.unsealed(bot=bot)
        library = await self.skills.workspace(bot=bot)

        async with self.plugins.open_turn(db=self.db, context=context, connected=connected) as (
            plugins,
            turns,
        ):
            agent = self.agents.build(
                context=context,
                selected=selected,
                system_context=system_context,
                plugins=plugins,
                turns=turns,
                library=library,
                meter=meter,
                live_usage=live_usage,
                steer=steer,
                journal=journal,
            )

            await journal.commit()
            with agent.parallel_tool_call_execution_mode(mode="sequential"):
                result = await agent.run(
                    user_prompt=text,
                    message_history=session.context,
                    workspace=workspace,
                    usage_limits=UsageLimits(request_limit=self.request_limit),
                    timeout=self.turn_timeout,
                )

            journal.check_replay()
            await sessions.update_session(
                db=self.db,
                session=session,
                context=result.all_messages(),
                workspace_id=session.workspace_id
                if workspace is None
                else self.workspace.workspace_id(backend=workspace),
            )

            for turn in turns:
                turn.messages = result.new_messages()

        return result.output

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
