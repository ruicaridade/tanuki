from datetime import datetime
from typing import Literal
from uuid import UUID

from pydantic import Field, JsonValue, SecretStr

from tanuki.schema.base import Schema
from tanuki.schema.harness import HarnessResult
from tanuki.schema.turn import TurnUsage
from tanuki_protocol.isolation import Placement
from tanuki_protocol.runtime import HarnessKind, RuntimeName

type WorkerState = Literal["ready", "draining", "revoked"]


class RuntimeProfile(Schema):
    name: RuntimeName
    harness: HarnessKind
    resumable: bool


class RuntimePool(Schema):
    placement: Placement = Placement()
    token: SecretStr = Field(min_length=32)
    models: tuple[str, ...] = Field(min_length=1)


class Completion(Schema):
    result: HarnessResult
    position: int
    participants: list[UUID | None]


class Progress(Schema):
    state: JsonValue
    usage: TurnUsage
    position: int
    participants: list[UUID | None]


class WorkerUpdate(Schema):
    state: WorkerState


class WorkerDetail(WorkerUpdate):
    worker: UUID
    models: frozenset[str]
    placement: Placement
    seen: datetime
    online: bool
    execution: UUID | None
