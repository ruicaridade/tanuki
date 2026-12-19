from collections.abc import Sequence
from dataclasses import dataclass, field
from pathlib import Path

from pydantic import JsonValue

from tanuki.lib.checkpoints import TurnJournal
from tanuki.lib.model_catalog import CatalogEntry
from tanuki.lib.plugin import McpServer
from tanuki.lib.skill_workspace import SkillLibrary
from tanuki.lib.steering import Steer
from tanuki.proto import WorkspaceBackend
from tanuki.schema.base import Schema
from tanuki.tools.base import ToolContext
from tanuki.tools.toolbox import BoundTool


@dataclass(frozen=True, kw_only=True)
class HarnessTurn:
    context: ToolContext
    model: CatalogEntry
    instructions: str
    text: str
    journal: TurnJournal
    timeout: float
    request_limit: int
    isolated: bool = False
    output_type: type[Schema] | None = None
    steer: Steer | None = None
    state: JsonValue = None
    workspace: WorkspaceBackend | None = None
    tools: Sequence[BoundTool] = ()
    servers: Sequence[McpServer] = ()
    skills: Sequence[Path] = ()
    libraries: Sequence[SkillLibrary] = ()
    environment: dict[str, str] = field(default_factory=dict)
    secrets: dict[str, str] = field(default_factory=dict, repr=False)
