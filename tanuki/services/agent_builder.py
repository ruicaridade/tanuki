from collections.abc import Sequence
from pathlib import Path
from typing import override

from pydantic_ai import Agent
from pydantic_ai.capabilities import AbstractCapability, Caching, WebFetch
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

from tanuki.errors.plugin import PluginEnvironmentConflictError
from tanuki.lib.checkpoints import CheckpointModel, CheckpointTools, TurnJournal
from tanuki.lib.models import BotModel
from tanuki.lib.plugin import Plugin, PluginTurn
from tanuki.lib.prompts import BOT_TEMPLATE, render
from tanuki.lib.skills import BOT_SKILLS, PACKAGE, SKILL_NAMES
from tanuki.lib.steering import Steer, Steering
from tanuki.lib.usage import UsageMeter
from tanuki.models.bot import Bot
from tanuki.proto import (
    AgentBuilderProtocol,
    BotAccessProtocol,
    WorkspaceProtocol,
)
from tanuki.schema.bot import BotBuiltinTool
from tanuki.tools.base import Tool, ToolContext
from tanuki.tools.optional import OptionalToolset
from tanuki.tools.toolbox import Toolbox

HUMANIZER = "humanizer"
COMPACTION_TARGET = 0.7
SUBAGENT_DEPTH = 1
SHELL_TOOLS = ("run_command", "start_command", "check_command", "stop_command")
FILE_TOOLS = {
    BotBuiltinTool.READ: ("read_file", "list_directory", "search_files", "find_files", "file_info"),
    BotBuiltinTool.WRITE: ("write_file", "create_directory"),
    BotBuiltinTool.EDIT: ("edit_file",),
}


class AgentBuilderService(AgentBuilderProtocol):
    def __init__(
        self,
        tools: list[Tool],
        access: BotAccessProtocol,
        skill_directories: Sequence[Path],
        workspace: WorkspaceProtocol,
    ) -> None:
        self.tools = tools
        self.access = access
        self.skill_directories = skill_directories
        self.workspace = workspace

    @override
    def needs_workspace(self, bot: Bot) -> bool:
        return bool(_file_tools(bot=bot)) or _shell(bot=bot)

    @override
    def build(
        self,
        *,
        context: ToolContext,
        selected: BotModel,
        system_context: str | None,
        plugins: Sequence[Plugin],
        turns: Sequence[PluginTurn],
        library: WorkspaceBackend | None,
        meter: UsageMeter,
        live_usage: UsageMeter,
        steer: Steer,
        journal: TurnJournal,
    ) -> Agent[None, str]:
        bot = context.bot
        tools = [*self.tools, *(tool for turn in turns for tool in turn.tools)]
        toolbox = Toolbox(tools=tools, access=self.access)
        environment, secrets = _environment(plugins=plugins, turns=turns)
        return Agent[None, str](
            model=CheckpointModel(wrapped=selected.model, journal=journal, live_usage=live_usage),
            model_settings=selected.settings,
            instructions=render(
                template=BOT_TEMPLATE,
                bot=bot,
                context=system_context,
                humanizer=HUMANIZER if HUMANIZER in SKILL_NAMES else None,
                workspace=self.workspace.facts() if context.workspace is not None else [],
                plugins=[turn.instructions for turn in turns if turn.instructions is not None],
            ),
            toolsets=[
                toolbox.toolset(context=context),
                *(
                    OptionalToolset(wrapped=toolset, source=plugin.name)
                    for plugin, turn in zip(plugins, turns, strict=True)
                    for toolset in turn.toolsets
                ),
            ],
            capabilities=[
                meter,
                Steering(steer=steer, journal=journal, participants=context.participants),
                CheckpointTools(journal=journal, local=toolbox.local_names(context=context)),
                *_capabilities(
                    bot=bot,
                    skills=[*self.skill_directories, *(skill for turn in turns for skill in turn.skills)],
                    libraries=[
                        source
                        for source in [*(turn.skill_library for turn in turns), library]
                        if source is not None
                    ],
                    environment=environment,
                    secrets=secrets,
                ),
            ],
        )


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
    libraries: Sequence[WorkspaceBackend],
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

    capabilities.extend(
        Skills([BOT_SKILLS], workspace=library, duplicate_names="keep_first", read_files=True)
        for library in libraries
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
