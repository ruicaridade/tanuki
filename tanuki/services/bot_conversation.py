from collections.abc import Mapping, Sequence
from contextlib import AsyncExitStack
from dataclasses import replace
from pathlib import Path
from typing import override
from uuid import UUID, uuid7

from pydantic_ai import Agent
from pydantic_ai.capabilities import AbstractCapability, Caching, WebFetch
from pydantic_ai.usage import UsageLimits
from pydantic_ai.workspaces import LocalWorkspaceBackend, WorkspaceBackend
from pydantic_ai_harness import (
    ClearToolResults,
    FileSystem,
    Planning,
    Shell,
    Skills,
    SubAgents,
    SummarizingCompaction,
    TieredCompaction,
)
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.bot import BotTurnError
from tanuki.errors.plugin import PluginEnvironmentConflictError
from tanuki.errors.session import BotMessageNotFoundError, SessionConflictError
from tanuki.lib.memory import private_memory_actor
from tanuki.lib.models import BotModel
from tanuki.lib.plugin import IntegrationPlugin, Plugin, PluginTurn
from tanuki.lib.prompts import BOT_TEMPLATE, render
from tanuki.lib.skills import BOT_SKILLS, PACKAGE, SKILL_NAMES
from tanuki.lib.steering import Steer, Steering
from tanuki.lib.usage import UsageMeter, record_usage
from tanuki.models.bot import Bot
from tanuki.models.session import BotSession
from tanuki.models.user import User
from tanuki.proto import (
    BotAccessProtocol,
    BotConversationProtocol,
    BotSkillProtocol,
    BotTurnProtocol,
    ConnectionResolverProtocol,
    SubscriptionManageProtocol,
    WorkspaceProtocol,
)
from tanuki.queries import session as sessions
from tanuki.schema.bot import BotBuiltinTool, BotMessageCreate, BotMessageDetail, BotMessageStatus
from tanuki.schema.connection import UnsealedConnection
from tanuki.schema.events.api import ApiMessageReceived
from tanuki.schema.events.bot import (
    BotTurnCompleted,
    BotTurnFailed,
    BotTurnRequested,
    BotTurnSkipped,
    TurnDelivery,
)
from tanuki.schema.turn import TurnReply, TurnUsage, parse_turn_reply
from tanuki.services.events import EventSink
from tanuki.services.model_catalog import ModelCatalog
from tanuki.tools.base import Tool, ToolContext
from tanuki.tools.optional import OptionalToolset
from tanuki.tools.toolbox import Toolbox

API_MEMORY_SCOPE = "api"
HUMANIZER = "humanizer"
COMPACTION_TARGET = 0.7
SUBAGENT_DEPTH = 1
SHELL_TOOLS = ("run_command", "start_command", "check_command", "stop_command")
FILE_TOOLS = {
    BotBuiltinTool.READ: ("read_file", "list_directory", "search_files", "find_files", "file_info"),
    BotBuiltinTool.WRITE: ("write_file", "create_directory"),
    BotBuiltinTool.EDIT: ("edit_file",),
}


class BotConversationService(BotConversationProtocol, BotTurnProtocol):
    def __init__(
        self,
        *,
        models: ModelCatalog,
        workspace: WorkspaceProtocol,
        db: AsyncSession,
        tools: list[Tool],
        access: BotAccessProtocol,
        plugins: Sequence[Plugin],
        subscriptions: SubscriptionManageProtocol,
        connections: ConnectionResolverProtocol,
        skills: BotSkillProtocol,
        skill_directories: Sequence[Path],
        events: EventSink,
        turn_timeout: float,
        request_limit: int,
    ) -> None:
        self.models = models
        self.workspace = workspace
        self.db = db
        self.tools = tools
        self.access = access
        self.plugins = plugins
        self.subscriptions = subscriptions
        self.connections = connections
        self.skills = skills
        self.skill_directories = skill_directories
        self.events = events
        self.turn_timeout = turn_timeout
        self.request_limit = request_limit

    @override
    async def send_message(self, bot: Bot, message: BotMessageCreate, user: User) -> BotMessageDetail:
        received = ApiMessageReceived(
            bot_id=bot.id,
            user_id=user.id,
            session_id=message.session_id or f"tanuki-{uuid7().hex}",
            text=message.text,
        )

        await self.events.emit(event=received)
        await self.events.emit(
            event=BotTurnRequested(
                causation_id=received.id,
                correlation_id=received.id,
                bot_id=bot.id,
                origin_event_id=received.id,
                origin_plugin=None,
                conversation_key=received.conversation_key,
                delivery=TurnDelivery.ORIGIN,
                initiator_user_id=user.id,
                subscription_id=None,
                actor_id=user.actor_id,
                memory_actor_id=private_memory_actor(API_MEMORY_SCOPE, user.actor_id),
                instruction=None,
            ),
        )
        return BotMessageDetail(
            message_id=received.id, session_id=received.session_id, status=BotMessageStatus.PENDING
        )

    @override
    async def read_message(self, bot: Bot, message_id: UUID, user: User) -> BotMessageDetail:
        received = await self.events.store.get_event(db=self.db, event_id=message_id)

        if (
            not isinstance(received, ApiMessageReceived)
            or received.bot_id != bot.id
            or received.user_id != user.id
        ):
            raise BotMessageNotFoundError(message_id=message_id)

        detail = BotMessageDetail(
            message_id=received.id, session_id=received.session_id, status=BotMessageStatus.PENDING
        )

        outcome = await self.events.store.find_turn_outcome(db=self.db, origin_event_id=received.id)

        if isinstance(outcome, BotTurnSkipped) and outcome.answered_by is not None:
            detail = detail.model_copy(update={"answered_by": outcome.answered_by})
            outcome = await self.events.store.find_turn_outcome(
                db=self.db, origin_event_id=outcome.answered_by
            )

        match outcome:
            case BotTurnCompleted(text=text):
                return detail.model_copy(update={"status": BotMessageStatus.COMPLETED, "text": text})
            case BotTurnSkipped(reason=reason):
                return detail.model_copy(update={"status": BotMessageStatus.SKIPPED, "reason": reason})
            case BotTurnFailed(reason=reason):
                return detail.model_copy(update={"status": BotMessageStatus.FAILED, "reason": reason})
            case _:
                return detail

    @override
    async def take_turn(
        self, context: ToolContext, system_context: str | None, text: str, steer: Steer
    ) -> TurnReply:
        reply, usage = await self._converse(
            context=context, system_context=system_context, text=text, steer=steer
        )
        return parse_turn_reply(text=reply, usage=usage)

    async def _converse(
        self, context: ToolContext, system_context: str | None, text: str, steer: Steer
    ) -> tuple[str, TurnUsage]:
        selected = self.models.model(bot=context.bot)
        meter = UsageMeter(price=selected.price)

        try:
            output = await self._run(
                context=context,
                system_context=system_context,
                text=text,
                steer=steer,
                selected=selected,
                meter=meter,
            )
        except Exception as error:
            raise BotTurnError(
                reason=str(error) or type(error).__name__, acted=meter.tool_calls > 0
            ) from error
        finally:
            record_usage(bot=context.bot, plugin=context.origin_plugin, usage=meter.usage())

        return output, meter.usage()

    async def _run(
        self,
        *,
        context: ToolContext,
        system_context: str | None,
        text: str,
        steer: Steer,
        selected: BotModel,
        meter: UsageMeter,
    ) -> str:
        bot = context.bot
        session = await self._open_session(context=context)
        working = bool(_file_tools(bot=bot)) or _shell(bot=bot)
        workspace = await self.workspace.attach(workspace_id=session.workspace_id) if working else None
        context = replace(context, workspace=workspace)

        connected = await self.connections.unsealed(bot=bot)
        library = await self.skills.workspace(bot=bot)

        async with AsyncExitStack() as stack:
            active = [plugin for plugin in self.plugins if _active(plugin=plugin, connected=connected)]
            turns = [
                await stack.enter_async_context(
                    plugin.connect(db=self.db, context=context, connection=connected[plugin.name])
                    if isinstance(plugin, IntegrationPlugin)
                    else plugin.turn(db=self.db, context=context)
                )
                for plugin in active
            ]
            environment, secrets = _environment(plugins=active, turns=turns)
            agent = Agent[None, str](
                model=selected.model,
                model_settings=selected.settings,
                instructions=render(
                    template=BOT_TEMPLATE,
                    bot=bot,
                    context=system_context,
                    humanizer=HUMANIZER if HUMANIZER in SKILL_NAMES else None,
                    workspace=self.workspace.facts() if working else [],
                    plugins=[turn.instructions for turn in turns if turn.instructions is not None],
                ),
                toolsets=[
                    Toolbox(
                        tools=[*self.tools, *(tool for turn in turns for tool in turn.tools)],
                        access=self.access,
                    ).toolset(context=context),
                    *(
                        OptionalToolset(wrapped=toolset, source=plugin.name)
                        for plugin, turn in zip(active, turns, strict=True)
                        for toolset in turn.toolsets
                    ),
                ],
                capabilities=[
                    meter,
                    Steering(steer=steer),
                    *_capabilities(
                        bot=bot,
                        skills=[*self.skill_directories, *(skill for turn in turns for skill in turn.skills)],
                        library=library,
                        environment=environment,
                        secrets=secrets,
                    ),
                ],
            )

            result = await agent.run(
                user_prompt=text,
                message_history=session.context,
                workspace=workspace,
                usage_limits=UsageLimits(request_limit=self.request_limit),
                timeout=self.turn_timeout,
            )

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
        if not await sessions.exists_session(db=self.db, session_id=context.session_id):
            return await sessions.create_session(
                db=self.db,
                session_id=context.session_id,
                bot_id=context.bot.id,
                memory_actor_id=context.memory_actor_id,
            )

        session = await sessions.get_session(db=self.db, session_id=context.session_id, lock=True)

        if session.bot_id != context.bot.id or session.memory_actor_id != context.memory_actor_id:
            raise SessionConflictError(session_id=context.session_id)

        return session


def _active(plugin: Plugin, connected: Mapping[str, UnsealedConnection]) -> bool:
    return not isinstance(plugin, IntegrationPlugin) or plugin.name in connected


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


def _capabilities(
    bot: Bot,
    skills: list[Path],
    library: WorkspaceBackend | None,
    environment: dict[str, str],
    secrets: dict[str, str],
) -> list[AbstractCapability[None]]:
    builtin = set(bot.config.builtin_tools)
    capabilities: list[AbstractCapability[None]] = [
        TieredCompaction(
            tiers=[ClearToolResults(), SummarizingCompaction()], target_fraction=COMPACTION_TARGET
        ),
        Skills([str(skill) for skill in skills], workspace=LocalWorkspaceBackend(PACKAGE), read_files=True),
    ]

    if library is not None:
        capabilities.append(
            Skills([BOT_SKILLS], workspace=library, duplicate_names="keep_first", read_files=True)
        )

    if BotBuiltinTool.WEB_FETCH in builtin:
        capabilities.append(WebFetch(native=False, local=True))

    if BotBuiltinTool.TODO_WRITE in builtin:
        capabilities.append(Planning())

    if _shell(bot=bot):
        capabilities.append(Shell(tools=SHELL_TOOLS, env=environment or None, secret_env=secrets or None))

    if file_tools := _file_tools(bot=bot):
        capabilities.append(FileSystem(tools=file_tools))

    if BotBuiltinTool.SUBAGENT in builtin:
        capabilities.append(SubAgents(include_self=True, max_depth=SUBAGENT_DEPTH))

    capabilities.append(Caching())
    return capabilities


def _shell(bot: Bot) -> bool:
    return BotBuiltinTool.SHELL in bot.config.builtin_tools


def _file_tools(bot: Bot) -> tuple[str, ...]:
    granted = set(bot.config.builtin_tools)
    return tuple(name for builtin, names in FILE_TOOLS.items() if builtin in granted for name in names)
