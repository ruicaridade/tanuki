from collections.abc import Mapping
from enum import StrEnum
from typing import Annotated

from pydantic import Field, JsonValue, StringConstraints, model_validator

from tanuki.schema.access import BotAccessLevel
from tanuki.schema.base import Schema
from tanuki.schema.connection import BotConnectionVersion, PluginName

ToolName = Annotated[str, StringConstraints(pattern=r"^[A-Za-z0-9_.-]{1,200}$")]


class Decision(StrEnum):
    ALLOW = "allow"
    APPROVAL = "approval"
    DENY = "deny"


class ArgumentRule(Schema):
    argument: str = Field(min_length=1)
    values: frozenset[str] | None = None
    prefix: str | None = Field(default=None, min_length=1)

    @model_validator(mode="after")
    def validate_constraint(self) -> ArgumentRule:
        if self.values is None and self.prefix is None:
            raise ValueError("A constraint requires allowed values or a prefix")
        return self

    def accepts(self, arguments: Mapping[str, JsonValue]) -> bool:
        value = arguments.get(self.argument)
        return (
            isinstance(value, str)
            and (self.values is None or value in self.values)
            and (self.prefix is None or value.startswith(self.prefix))
        )


class ToolPermission(Schema):
    name: ToolName
    description: str = ""
    server: str | None = Field(default=None, min_length=1)
    level: BotAccessLevel = BotAccessLevel.USE
    external_write: bool = True
    enforced: dict[str, str | bool] = Field(default_factory=dict)
    arguments: frozenset[str] | None = None
    default: Decision = Decision.DENY
    constraints: tuple[ArgumentRule, ...] = ()

    @model_validator(mode="after")
    def validate_namespace(self) -> ToolPermission:
        if self.server is not None and (
            not self.name.startswith(f"{self.server}_") or self.name == f"{self.server}_"
        ):
            raise ValueError("MCP tool names must include the server prefix")
        return self


class PluginGrant(Schema):
    binding: BotConnectionVersion | None = None
    plugin: PluginName
    tool: ToolName
    decision: Decision
    constraints: tuple[ArgumentRule, ...] = ()


class PermissionDetail(ToolPermission):
    plugin: str
    decision: Decision
    bot_constraints: tuple[ArgumentRule, ...] = ()


class PermissionUpdate(Schema):
    decision: Decision
    constraints: tuple[ArgumentRule, ...] | None = None
