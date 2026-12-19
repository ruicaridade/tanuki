from collections.abc import Sequence
from pathlib import Path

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

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.harness import HarnessTurn
from tanuki.lib.skills import BOT_SKILLS, PACKAGE
from tanuki.models.bot import Bot
from tanuki.plugins.harnesses.pydantic_ai.checkpoints import CheckpointModel, CheckpointTools
from tanuki.plugins.harnesses.pydantic_ai.model import BotModel
from tanuki.plugins.harnesses.pydantic_ai.skill_workspace import SkillWorkspace
from tanuki.plugins.harnesses.pydantic_ai.steering import Steering
from tanuki.plugins.harnesses.pydantic_ai.toolbox import toolsets
from tanuki.plugins.harnesses.pydantic_ai.usage import UsageMeter
from tanuki.schema.bot import BotBuiltinTool

RESERVED_SKILL_NAMES = frozenset(
    capability.id
    for capability in (Caching, Planning, Skills, SubAgents, WebFetch)
    if capability.id is not None
)
COMPACTION_TARGET = 0.7
SUBAGENT_DEPTH = 1
SHELL_TOOLS = ("run_command", "start_command", "check_command", "stop_command")
FILE_TOOLS = {
    BotBuiltinTool.READ: ("read_file", "list_directory", "search_files", "find_files", "file_info"),
    BotBuiltinTool.WRITE: ("write_file", "create_directory"),
    BotBuiltinTool.EDIT: ("edit_file",),
}


def build_agent(
    turn: HarnessTurn, selected: BotModel, meter: UsageMeter, live_usage: UsageMeter
) -> Agent[None, str]:
    if turn.steer is None:
        raise PluginRegistrationError("conversation requires steering")
    return Agent[None, str](
        model=CheckpointModel(wrapped=selected.model, journal=turn.journal, live_usage=live_usage),
        model_settings=selected.settings,
        instructions=turn.instructions,
        toolsets=toolsets(turn=turn),
        capabilities=[
            meter,
            Steering(steer=turn.steer),
            CheckpointTools(
                journal=turn.journal,
                local=frozenset(tool.spec.name for tool in turn.tools if not tool.spec.external_write),
            ),
            *_capabilities(
                bot=turn.context.bot,
                skills=list(turn.skills),
                libraries=[
                    SkillWorkspace(identity=library.identity, files=library.files)
                    for library in turn.libraries
                ],
                environment=turn.environment,
                secrets=turn.secrets,
            ),
        ],
    )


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
