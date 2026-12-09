from collections.abc import Sequence
from contextlib import AsyncExitStack
from dataclasses import replace
from pathlib import Path
from typing import override
from uuid import uuid7

from pydantic_ai import Agent
from pydantic_ai.capabilities import AbstractCapability, Caching, WebFetch
from pydantic_ai.exceptions import AgentRunError
from pydantic_ai.usage import UsageLimits
from pydantic_ai.workspaces import LocalWorkspaceBackend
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
from tanuki.lib.memory import PUBLIC_MEMORY_ACTOR, private_memory_actor
from tanuki.lib.plugin import Plugin
from tanuki.lib.prompts import BOT_TEMPLATE, render
from tanuki.lib.skills import PACKAGE, SKILL_NAMES, SKILLS
from tanuki.models.bot import Bot
from tanuki.proto import (
    BotConversationProtocol,
    BotTurnProtocol,
    BrowserProtocol,
    ModelCatalogProtocol,
    SandboxProtocol,
    SubscriptionManageProtocol,
)
from tanuki.schema.bot import BotBuiltinTool, BotMessageCreate, BotMessageDetail, BotTool
from tanuki.schema.turn import TurnReply, parse_turn_reply
from tanuki.services.events import EventSink
from tanuki.services.transcripts import TranscriptStore
from tanuki.tools.base import Tool, ToolContext
from tanuki.tools.memory import MemoryTool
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
        models: ModelCatalogProtocol,
        sandbox: SandboxProtocol,
        browser: BrowserProtocol,
        db: AsyncSession,
        transcripts: TranscriptStore,
        tools: list[Tool],
        plugins: Sequence[Plugin],
        subscriptions: SubscriptionManageProtocol,
        events: EventSink,
        turn_timeout: float,
        request_limit: int,
    ) -> None:
        self.models = models
        self.sandbox = sandbox
        self.browser = browser
        self.db = db
        self.transcripts = transcripts
        self.tools = tools
        self.plugins = plugins
        self.subscriptions = subscriptions
        self.events = events
        self.turn_timeout = turn_timeout
        self.request_limit = request_limit

    @override
    async def send_message(self, bot: Bot, message: BotMessageCreate) -> BotMessageDetail:
        session_id = message.session_id or f"tanuki-{uuid7().hex}"
        context = ToolContext(
            bot=bot,
            session_id=session_id,
            actor_id=message.actor_id,
            memory_actor_id=private_memory_actor(API_MEMORY_SCOPE, message.actor_id),
            origin=None,
            origin_plugin=None,
            connected=await self.subscriptions.connected_plugins(bot=bot),
            events=self.events,
        )
        text = await self._converse(context=context, system_context=None, text=message.text)
        return BotMessageDetail(session_id=session_id, text=text)

    @override
    async def take_turn(self, context: ToolContext, system_context: str, text: str) -> TurnReply:
        return parse_turn_reply(
            text=await self._converse(context=context, system_context=system_context, text=text)
        )

    async def _converse(self, context: ToolContext, system_context: str | None, text: str) -> str:
        bot = context.bot
        session = await self.transcripts.open_session(
            bot=bot, session_id=context.session_id, memory_actor_id=context.memory_actor_id
        )
        sandboxed = bool(_file_tools(bot=bot)) or _shell(bot=bot)
        workspace = await self.sandbox.attach(workspace_id=session.workspace_id) if sandboxed else None
        browsing = BotTool.BROWSER.value in bot.tools
        browser = self.browser.attach(browser_id=session.browser_id) if browsing else None
        context = replace(context, browser=browser)
        selected = self.models.model(bot=bot)

        async with AsyncExitStack() as stack:
            turns = [
                await stack.enter_async_context(plugin.turn(db=self.db, context=context))
                for plugin in self.plugins
            ]
            agent = Agent[None, str](
                model=selected.model,
                model_settings=selected.settings,
                instructions=render(
                    template=BOT_TEMPLATE,
                    bot=bot,
                    context=system_context,
                    humanizer=HUMANIZER if HUMANIZER in SKILL_NAMES else None,
                    memory_search=MemoryTool.search_memory.__name__,
                    memory_read=MemoryTool.read_conversation.__name__,
                    public_memory=context.memory_actor_id == PUBLIC_MEMORY_ACTOR,
                    sandbox=self.sandbox.facts() if sandboxed else [],
                    browser=self.browser.facts() if browsing else [],
                    plugins=[turn.instructions for turn in turns if turn.instructions is not None],
                ),
                toolsets=[
                    Toolbox(tools=[*self.tools, *(tool for turn in turns for tool in turn.tools)]).toolset(
                        context=context
                    )
                ],
                capabilities=_capabilities(
                    bot=bot, skills=[skill for turn in turns for skill in turn.skills]
                ),
            )

            try:
                result = await agent.run(
                    user_prompt=text,
                    message_history=session.context,
                    workspace=workspace,
                    usage_limits=UsageLimits(request_limit=self.request_limit),
                    timeout=self.turn_timeout,
                )
            except AgentRunError as error:
                raise BotTurnError(reason=str(error)) from error
            finally:
                if browser is not None:
                    await browser.close()

            await self.transcripts.record(
                session=session,
                messages=result.new_messages(),
                context=result.all_messages(),
                workspace_id=session.workspace_id
                if workspace is None
                else self.sandbox.workspace_id(backend=workspace),
                browser_id=session.browser_id if browser is None else browser.browser_id(),
            )

            for turn in turns:
                turn.messages = result.new_messages()

        return result.output


def _capabilities(bot: Bot, skills: list[Path]) -> list[AbstractCapability[None]]:
    builtin = set(bot.config.builtin_tools)
    capabilities: list[AbstractCapability[None]] = [
        TieredCompaction(
            tiers=[ClearToolResults(), SummarizingCompaction()], target_fraction=COMPACTION_TARGET
        ),
        Skills(
            [SKILLS.name, *(str(skill.relative_to(PACKAGE)) for skill in skills)],
            workspace=LocalWorkspaceBackend(PACKAGE),
        ),
    ]

    if BotBuiltinTool.WEB_FETCH in builtin:
        capabilities.append(WebFetch(native=False, local=True))

    if BotBuiltinTool.TODO_WRITE in builtin:
        capabilities.append(Planning())

    if _shell(bot=bot):
        capabilities.append(Shell(tools=SHELL_TOOLS))

    if file_tools := _file_tools(bot=bot):
        capabilities.append(FileSystem(tools=file_tools))

    if BotBuiltinTool.SUBAGENT in builtin:
        capabilities.append(SubAgents(include_self=True, max_depth=SUBAGENT_DEPTH))

    capabilities.append(Caching())
    return capabilities


def _shell(bot: Bot) -> bool:
    return BotTool.CODE_INTERPRETER.value in bot.tools or BotBuiltinTool.SHELL in bot.config.builtin_tools


def _file_tools(bot: Bot) -> tuple[str, ...]:
    granted = (
        set(FILE_TOOLS)
        if BotTool.CODE_INTERPRETER.value in bot.tools
        else set(bot.config.builtin_tools) & set(FILE_TOOLS)
    )
    return tuple(name for builtin, names in FILE_TOOLS.items() if builtin in granted for name in names)
