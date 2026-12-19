from uuid import UUID

from pydantic import Field, SecretStr

from tanuki.schema.base import Schema
from tanuki.schema.harness import HarnessResult


class RuntimePool(Schema):
    token: SecretStr = Field(min_length=32)
    models: tuple[str, ...] = Field(min_length=1)


class Completion(Schema):
    result: HarnessResult
    position: int
    participants: list[UUID | None]
