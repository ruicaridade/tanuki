from datetime import datetime
from enum import StrEnum
from typing import Annotated

from pydantic import ConfigDict, Field, StringConstraints

from tanuki.schema.base import Schema
from tanuki.schema.harness import HarnessActorId, HarnessSessionId, HarnessStopReason

BotName = Annotated[str, StringConstraints(pattern=r"^[a-z][a-z0-9_]{0,31}$")]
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


class BotCreate(Schema):
    name: BotName
    description: BotDescription
    soul: BotSoul
    model_id: BotModelId | None = None
    tools: list[BotTool] = Field(default_factory=list)


class BotPatch(Schema):
    name: BotName | None = None
    description: BotDescription | None = None
    soul: BotSoul | None = None
    model_id: BotModelId | None = None
    tools: list[BotTool] | None = None


class BotUpdate(BotPatch):
    bot: BotName


class BotProfilePatch(Schema):
    name: BotName | None = None
    description: BotDescription | None = None


class BotDetail(Schema):
    model_config = ConfigDict(from_attributes=True)

    name: str
    description: str
    soul: str
    instructions: str | None
    dreamed_at: datetime | None
    model_id: str
    tools: list[BotTool]
    builtin: bool
    status: BotStatus
    failure_reason: str | None
    harness_arn: str | None
    created_at: datetime
    updated_at: datetime


class BotListItem(Schema):
    model_config = ConfigDict(from_attributes=True)

    name: str
    description: str
    tools: list[BotTool]
    status: BotStatus


class BotPromptDetail(Schema):
    prompt: str


class BotMessageCreate(Schema):
    session_id: HarnessSessionId | None = None
    actor_id: HarnessActorId = "api"
    text: Annotated[str, StringConstraints(min_length=1, max_length=50000)]


class BotMessageDetail(Schema):
    session_id: str
    text: str
    stop_reason: HarnessStopReason | None
