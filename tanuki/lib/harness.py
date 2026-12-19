from collections.abc import Sequence
from dataclasses import dataclass, field
from decimal import Decimal
from pathlib import Path

from pydantic import JsonValue

from tanuki.lib.checkpoints import TurnJournal
from tanuki.lib.model_catalog import CatalogEntry
from tanuki.lib.plugin import McpServer
from tanuki.lib.skill_workspace import SkillLibrary
from tanuki.lib.steering import Steer
from tanuki.proto import WorkspaceBackend
from tanuki.schema.base import Schema
from tanuki.schema.turn import TurnUsage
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

    fresh: list[TurnUsage] = field(default_factory=list, init=False, repr=False)
    restored: list[TurnUsage] = field(default_factory=list, init=False, repr=False)

    def report_usage(self, usage: TurnUsage, step: str | None = None) -> None:
        if step is not None and step in self.journal.recorded:
            self.restored.append(usage)
        else:
            self.fresh.append(usage)

    def total_usage(self) -> TurnUsage:
        return sum_usage(entries=[*self.fresh, *self.restored])


def sum_usage(entries: Sequence[TurnUsage]) -> TurnUsage:
    costs = [entry.cost_usd for entry in entries if entry.cost_usd is not None]
    return TurnUsage(
        requests=sum(entry.requests for entry in entries),
        input_tokens=sum(entry.input_tokens for entry in entries),
        output_tokens=sum(entry.output_tokens for entry in entries),
        cache_read_tokens=sum(entry.cache_read_tokens for entry in entries),
        cache_write_tokens=sum(entry.cache_write_tokens for entry in entries),
        tool_calls=sum(entry.tool_calls for entry in entries),
        cost_usd=sum(costs, Decimal(0)) if len(costs) == len(entries) else None,
    )
