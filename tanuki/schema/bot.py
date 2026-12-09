from datetime import datetime
from enum import StrEnum
from typing import Annotated

from pydantic import ConfigDict, Field, StringConstraints

from tanuki.schema.avatar import BotAvatar
from tanuki.schema.base import Schema, describe_choices

BotSessionId = Annotated[
    str, StringConstraints(min_length=1, max_length=100, pattern=r"^[a-zA-Z0-9][a-zA-Z0-9_-]*$")
]
BotName = Annotated[str, StringConstraints(pattern=r"^[a-z][a-z0-9_]{0,31}$")]
BotDisplayName = Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=35)]
BotDescription = Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=500)]
BotSoul = Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=20000)]
BotModelId = Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=200)]
BotActorId = Annotated[
    str, StringConstraints(min_length=1, max_length=100, pattern=r"^[a-zA-Z0-9][a-zA-Z0-9_-]*$")
]


class BotChannel(StrEnum):
    API = "api"
    EVENT = "event"


class BotTool(StrEnum):
    CODE_INTERPRETER = "code_interpreter"
    BROWSER = "browser"


class BotBuiltinTool(StrEnum):
    SHELL = "shell"
    READ = "read"
    WRITE = "write"
    EDIT = "edit"
    TODO_WRITE = "todo_write"
    SUBAGENT = "subagent"
    WEB_FETCH = "web_fetch"


class BotThinking(StrEnum):
    FAST = "fast"
    DEEP = "deep"


BOT_TOOLS = {
    BotTool.CODE_INTERPRETER: "a sandbox with a shell and every file tool, to run code and work with files",
    BotTool.BROWSER: "a web browser to open pages, click, type and take screenshots",
}
BUILTIN_TOOLS = {
    BotBuiltinTool.SHELL: "run commands in the sandbox",
    BotBuiltinTool.READ: "read, list and search files in the sandbox",
    BotBuiltinTool.WRITE: "create files and directories in the sandbox",
    BotBuiltinTool.EDIT: "edit files in the sandbox",
    BotBuiltinTool.TODO_WRITE: "keep a plan for long tasks",
    BotBuiltinTool.SUBAGENT: "hand a task to a copy of itself",
    BotBuiltinTool.WEB_FETCH: "read web pages",
}
THINKING = {
    BotThinking.FAST: "quick answers, for most chat",
    BotThinking.DEEP: "thinks longer first, for research, analysis, planning and tricky problems, but slower",
}


class BotModelName(StrEnum):
    CLAUDE_OPUS = "Claude Opus 5.5"
    CLAUDE_SONNET = "Claude Sonnet 5.5"
    CLAUDE_HAIKU = "Claude Haiku 5.5"
    AMAZON_ERGO = "Amazon Ergo"
    GPT_ASTRA = "GPT-6.2 Astra"
    GPT_SOL = "GPT-6.2 Sol"
    GROK = "Grok 4.7"
    GLM = "GLM 5.4"
    KIMI = "Kimi K3.1"


BotTools = Annotated[
    list[BotTool], Field(description=f"Leave empty unless the bot needs them. {describe_choices(BOT_TOOLS)}")
]
BuilderHandle = Annotated[
    BotName,
    Field(
        description="Internal handle for tools, derived from display_name, as venue_scout from Venue Scout"
    ),
]
BuilderDisplayName = Annotated[
    BotDisplayName, Field(description="The name people see and call the bot by, as Venue Scout or Marlowe")
]
BuilderDescription = Annotated[
    BotDescription,
    Field(
        description=(
            "One or two sentences on what the bot does; people and bots read it to decide when to involve it"
        )
    ),
]
BuilderSoul = Annotated[
    BotSoul,
    Field(
        description=(
            "Who the bot is, in the second person (You are ...): role, personality, voice, what it should "
            "and shouldn't do, how it works with people. Only the lasting core; the bot remembers "
            "conversations itself"
        )
    ),
]


class BotConfig(Schema):
    builtin_tools: Annotated[
        list[BotBuiltinTool],
        Field(
            default_factory=list,
            description=f"Leave empty unless the bot needs them. {describe_choices(BUILTIN_TOOLS)}",
        ),
    ]
    max_concurrency: (
        Annotated[int, Field(ge=1, le=50, description="Most turns the bot runs at once")] | None
    ) = None
    thinking: Annotated[BotThinking, Field(description=describe_choices(THINKING))] = BotThinking.FAST


class BotCreate(Schema):
    name: BotName
    display_name: BotDisplayName | None = None
    description: BotDescription
    soul: BotSoul
    model_id: BotModelId | None = None
    tools: Annotated[list[BotTool], Field(default_factory=list)]
    config: Annotated[BotConfig, Field(default_factory=BotConfig)]
    avatar: BotAvatar | None = None


class BotBuilderCreate(Schema):
    name: BuilderHandle
    display_name: BuilderDisplayName
    description: BuilderDescription
    soul: BuilderSoul
    model: BotModelName
    tools: Annotated[BotTools, Field(default_factory=list)]
    config: Annotated[BotConfig, Field(default_factory=BotConfig)]
    avatar: BotAvatar


class BotBuilderUpdate(Schema):
    bot: Annotated[BotName, Field(description="Handle of the bot to change")]
    name: BuilderHandle | None = None
    display_name: BuilderDisplayName | None = None
    description: BuilderDescription | None = None
    soul: BuilderSoul | None = None
    model: BotModelName | None = None
    tools: BotTools | None = None
    config: BotConfig | None = None
    avatar: BotAvatar | None = None


class BotPatch(Schema):
    name: BotName | None = None
    display_name: BotDisplayName | None = None
    description: BotDescription | None = None
    soul: BotSoul | None = None
    model_id: BotModelId | None = None
    tools: list[BotTool] | None = None
    config: BotConfig | None = None
    avatar: BotAvatar | None = None


class BotUpdate(BotPatch):
    bot: BotName


class BotProfilePatch(Schema):
    name: BotName | None = None
    display_name: BotDisplayName | None = None
    description: BotDescription | None = None
    config: BotConfig | None = None
    avatar: BotAvatar | None = None


class BotDetail(Schema):
    model_config = ConfigDict(from_attributes=True)

    name: str
    display_name: str
    description: str
    soul: str
    model_id: str
    tools: list[BotTool]
    config: BotConfig
    avatar: BotAvatar
    builtin: bool
    created_at: datetime
    updated_at: datetime


class BotListItem(Schema):
    model_config = ConfigDict(from_attributes=True)

    name: str
    display_name: str
    description: str
    model_id: str
    tools: list[BotTool]
    config: BotConfig
    avatar: BotAvatar


class BotBuilderListItem(Schema):
    name: str
    display_name: str
    description: str
    model: str
    tools: list[BotTool]
    config: BotConfig
    avatar: BotAvatar


class BotModelAlternative(Schema):
    name: BotModelName
    difference: str


class BotModelListItem(Schema):
    name: BotModelName
    summary: str
    best_for: str
    alternatives: list[BotModelAlternative]
    default: bool


class BotMessageCreate(Schema):
    session_id: BotSessionId | None = None
    actor_id: BotActorId = "api"
    text: Annotated[str, StringConstraints(min_length=1, max_length=50000)]


class BotMessageDetail(Schema):
    session_id: str
    text: str
