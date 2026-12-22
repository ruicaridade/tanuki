from collections.abc import Awaitable, Callable, Mapping
from dataclasses import dataclass, field
from pathlib import Path
from typing import TYPE_CHECKING

import httpx2
from pydantic import BaseModel, SecretStr

from tanuki.lib.turns.workspace import PrepareWorkspace
from tanuki.schema.connection import JsonObject
from tanuki.schema.events.base import Event
from tanuki.schema.harness import HarnessMessage
from tanuki.schema.mcp import McpResult
from tanuki.schema.permission import ArgumentRule

if TYPE_CHECKING:
    from tanuki.tools.base import Tool


@dataclass(frozen=True, kw_only=True)
class McpServer:
    url: str
    prefix: str
    token: SecretStr | None = None
    issue_token: Callable[[], Awaitable[SecretStr]] | None = None
    headers: Mapping[str, str] = field(default_factory=dict)
    client: httpx2.AsyncClient | None = None
    transport: httpx2.AsyncBaseTransport | None = None
    constraints: tuple[ArgumentRule, ...] = ()
    read_prefixes: tuple[str, ...] = ()
    tools: frozenset[str] | None = None


@dataclass(frozen=True, kw_only=True)
class ResourceFact:
    identity: str
    scope: str
    additional_scopes: tuple[str, ...] = ()


@dataclass(frozen=True, kw_only=True)
class ResourceRule:
    argument: str
    lookup: Callable[[str], Awaitable[str | ResourceFact]]
    values: frozenset[str] | None = None
    different_from: str | None = None


@dataclass(frozen=True, kw_only=True)
class SubscriptionRule:
    event_type: str
    group: str
    target: str


@dataclass(frozen=True, kw_only=True)
class ToolRequirements:
    input_model: type[BaseModel] | None = None
    constraints: tuple[ArgumentRule, ...] = ()
    enforced: Mapping[str, str | bool] = field(default_factory=dict)
    resource: ResourceRule | None = None
    subscription: SubscriptionRule | None = None
    receipt: Callable[[JsonObject, McpResult], Event] | None = None


@dataclass(frozen=True, kw_only=True)
class SkillLibrary:
    identity: str
    files: Mapping[str, bytes]


@dataclass
class PluginTurn:
    requirements: Mapping[str, ToolRequirements] = field(default_factory=dict)
    tools: list[Tool] = field(default_factory=list)
    servers: list[McpServer] = field(default_factory=list)
    instructions: str | None = None
    skills: list[Path] = field(default_factory=list)
    skill_library: SkillLibrary | None = None
    environment: dict[str, str] = field(default_factory=dict)
    secrets: dict[str, str] = field(default_factory=dict, repr=False)
    messages: list[HarnessMessage] = field(default_factory=list)
    prepare: PrepareWorkspace | None = None
