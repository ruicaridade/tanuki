from datetime import datetime
from enum import StrEnum
from typing import Annotated

from pydantic import ConfigDict, Field, StringConstraints

from tanuki.schema.avatar import BotAvatar
from tanuki.schema.base import Schema
from tanuki.schema.harness import HarnessActorId, HarnessSessionId, HarnessStopReason

BotName = Annotated[str, StringConstraints(pattern=r"^[a-z][a-z0-9_]{0,31}$")]
BotDisplayName = Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=35)]
BotDescription = Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=500)]
BotSoul = Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=20000)]
BotModelId = Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=200)]


class BotStatus(StrEnum):
    CREATING = "creating"
    UPDATING = "updating"
    READY = "ready"
    FAILED = "failed"


class BotChannel(StrEnum):
    API = "api"
    EVENT = "event"


class BotTool(StrEnum):
    BROWSER = "browser"
    CODE_INTERPRETER = "code_interpreter"


class BotBuiltinTool(StrEnum):
    SHELL = "shell"
    READ = "read"
    WRITE = "write"
    EDIT = "edit"
    TODO_WRITE = "todo_write"
    RETRIEVE_CONTEXT = "retrieve_context"
    SUBAGENT = "subagent"
    WEB_FETCH = "web_fetch"


class BotThinking(StrEnum):
    FAST = "fast"
    DEEP = "deep"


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


class BotConfig(Schema):
    builtin_tools: Annotated[list[BotBuiltinTool], Field(default_factory=list)]
    max_concurrency: Annotated[int, Field(ge=1, le=50)] | None = None
    thinking: BotThinking = BotThinking.FAST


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
    name: BotName
    display_name: BotDisplayName
    description: BotDescription
    soul: BotSoul
    model: BotModelName
    tools: Annotated[list[BotTool], Field(default_factory=list)]
    config: Annotated[BotConfig, Field(default_factory=BotConfig)]
    avatar: BotAvatar


class BotBuilderUpdate(Schema):
    bot: BotName
    name: BotName | None = None
    display_name: BotDisplayName | None = None
    description: BotDescription | None = None
    soul: BotSoul | None = None
    model: BotModelName | None = None
    tools: list[BotTool] | None = None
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
    status: BotStatus
    failure_reason: str | None
    harness_arn: str | None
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
    status: BotStatus


class BotBuilderListItem(Schema):
    name: str
    display_name: str
    description: str
    model: str
    tools: list[BotTool]
    config: BotConfig
    avatar: BotAvatar
    status: BotStatus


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
    session_id: HarnessSessionId | None = None
    actor_id: HarnessActorId = "api"
    text: Annotated[str, StringConstraints(min_length=1, max_length=50000)]


class BotMessageDetail(Schema):
    session_id: str
    text: str
    stop_reason: HarnessStopReason | None
