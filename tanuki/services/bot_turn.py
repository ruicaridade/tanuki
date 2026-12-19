from collections.abc import Sequence
from dataclasses import replace
from pathlib import Path
from typing import override

from sqlalchemy.ext.asyncio import AsyncSession
from tanuki_protocol.isolation import Placement

from tanuki.errors.harness import HarnessRequestError
from tanuki.errors.plugin import PluginEnvironmentConflictError
from tanuki.errors.session import SessionConflictError, SessionHarnessConflictError
from tanuki.lib.checkpoints import TurnJournal
from tanuki.lib.harness import HarnessTurn
from tanuki.lib.model_catalog import ModelCatalog
from tanuki.lib.plugin import Plugin, PluginTurn
from tanuki.lib.prompts import BOT_TEMPLATE, render
from tanuki.lib.skills import SKILL_NAMES
from tanuki.lib.steering import Steer, checkpoint_steering
from tanuki.models.session import BotSession
from tanuki.proto import (
    BotAccessProtocol,
    BotSkillProtocol,
    BotTurnProtocol,
    ConnectionResolverProtocol,
    TurnPluginsProtocol,
    WorkspaceProtocol,
)
from tanuki.queries import session as sessions
from tanuki.schema.bot import BotBuiltinTool
from tanuki.schema.events.base import Conversational
from tanuki.schema.harness import HarnessResult, HarnessState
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
        workspace: WorkspaceProtocol,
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
        origin = context.origin
        if isinstance(origin, Conversational) and origin.isolated:
            model = self.models.get(model_id=origin.isolated_model_id or context.bot.model_id)
            result = await self._execute(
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
        if isinstance(session.context, HarnessState):
            if session.context.harness != model.harness.name:
                raise SessionHarnessConflictError()
            state = session.context.payload
        elif session.context and not model.harness.accepts_legacy_history:
            raise SessionHarnessConflictError()
        else:
            state = session.context or None

        working = not model.harness.manages_workspace and any(
            tool in bot.config.builtin_tools
            for tool in (BotBuiltinTool.SHELL, BotBuiltinTool.READ, BotBuiltinTool.WRITE, BotBuiltinTool.EDIT)
        )
        workspace = await self.workspace.attach(workspace_id=session.workspace_id) if working else None
        if workspace is not None:
            context = replace(context, workspace=model.harness.files(backend=workspace))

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
            environment, secrets = _environment(plugins=plugins, turns=turns)
            instructions = render(
                template=BOT_TEMPLATE,
                bot=bot,
                context=system_context,
                humanizer="humanizer" if "humanizer" in SKILL_NAMES else None,
                workspace=self.workspace.facts() if workspace is not None else [],
                plugins=[turn.instructions for turn in turns if turn.instructions is not None],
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
                state=state,
                workspace=workspace,
                tools=tuple(
                    ToolRegistry(
                        tools=[*self.tools, *(tool for turn in turns for tool in turn.tools)],
                        context=context,
                        access=self.access,
                    ).tools.values()
                ),
                servers=[server for turn in turns for server in turn.servers],
                skills=[*self.skill_directories, *(skill for turn in turns for skill in turn.skills)],
                libraries=[
                    source
                    for source in [*(turn.skill_library for turn in turns), library]
                    if source is not None
                ],
                environment=environment,
                secrets=secrets,
            )

            await journal.commit()
            result = await self._execute(turn=request)
            await sessions.update_session(
                db=self.db,
                session=session,
                context=HarnessState(harness=model.harness.name, payload=result.state),
                workspace_id=session.workspace_id
                if workspace is None
                else self.workspace.workspace_id(backend=workspace),
            )

            for turn in turns:
                turn.messages = result.messages

        return parse_turn_reply(text=result.output, usage=result.usage)

    async def _execute(self, turn: HarnessTurn) -> HarnessResult:
        if not turn.model.harness.manages_workspace and not Placement().satisfies(
            policy=turn.context.bot.config.isolation
        ):
            raise HarnessRequestError("Isolation requirements need a compatible remote worker")
        limit = turn.context.bot.config.isolation.timeout_seconds
        if limit is not None:
            turn = replace(turn, timeout=min(turn.timeout, limit))
        result = await turn.model.harness.run(turn=turn)
        turn.journal.check_replay()
        return result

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


def _environment(
    plugins: Sequence[Plugin], turns: Sequence[PluginTurn]
) -> tuple[dict[str, str], dict[str, str]]:
    environment: dict[str, str] = {}
    secrets: dict[str, str] = {}
    owners: dict[str, str] = {}

    for plugin, turn in zip(plugins, turns, strict=True):
        for merged, values in ((environment, turn.environment), (secrets, turn.secrets)):
            for name, value in values.items():
                if name in owners:
                    raise PluginEnvironmentConflictError(name=name, plugins=(owners[name], plugin.name))

                merged[name] = value
                owners[name] = plugin.name

    return environment, secrets
