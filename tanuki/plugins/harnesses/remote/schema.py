from uuid import UUID

from pydantic import Field, SecretStr
from tanuki_protocol.isolation import Placement

from tanuki.schema.base import Schema
from tanuki.schema.harness import HarnessResult


class RuntimePool(Schema):
    placement: Placement = Placement()
    token: SecretStr = Field(min_length=32)
    models: tuple[str, ...] = Field(min_length=1)


class Completion(Schema):
    result: HarnessResult
    position: int
    participants: list[UUID | None]
