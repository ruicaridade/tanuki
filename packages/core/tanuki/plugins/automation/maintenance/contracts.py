import json
import re

from tanuki.plugin.registry import PluginRegistry
from tanuki.plugins.automation.maintenance.schema import AcceptanceCases
from tanuki.plugins.automation.schedules.events import ScheduleTriggered
from tanuki.plugins.automation.workflows import triggers
from tanuki.plugins.automation.workflows.schema import WorkflowAuthoringDetail
from tanuki.tools.base import ToolSpec


def tools(registry: PluginRegistry) -> dict[str, ToolSpec]:
    return {
        spec.name: spec
        for plugin in registry.plugins.values()
        for group in plugin.simulation_tools
        for spec in group.specs.values()
        if not spec.external_write and group.grant is None
    }


def catalogue(
    registry: PluginRegistry, options: WorkflowAuthoringDetail, intent: str
) -> tuple[str, tuple[str, ...]]:
    lines = ["Event types and fields (? means nullable):"]
    for trigger in options.triggers:
        kind = registry.events.types[trigger.event_type]
        fields = ",".join(f"{field}:{triggers.field_type(kind=kind, name=field)}" for field in trigger.fields)
        lines.append(f"{trigger.event_type} {fields}")
    words = set(re.findall(r"[a-z0-9_]+", intent.casefold()))
    selected: list[str] = []
    for name, plugin in registry.plugins.items():
        if name in registry.integrations and name not in options.connected_plugins:
            continue
        mentioned = name in words or bool(
            "_" in name and re.search(r"\b" + re.escape(name.replace("_", " ")) + r"\b", intent.casefold())
        )
        for group in plugin.simulation_tools:
            if group.grant is not None:
                continue
            for spec in group.specs.values():
                if spec.external_write or (spec.name not in words and not mentioned):
                    continue
                selected.append(spec.name)
                contract = {
                    "input": spec.input_model.model_json_schema(),
                    "result": spec.output.json_schema(mode="serialization"),
                }
                lines.append(f"Tool {spec.name} " + json.dumps(contract, separators=(",", ":")))
    return "\n".join(lines), tuple(selected)


def validate(
    registry: PluginRegistry,
    spec: AcceptanceCases,
    event_fields: dict[str, list[str]],
    tool_names: tuple[str, ...],
) -> None:
    kind = registry.events.types.get(spec.event_type)
    if not kind or (event_fields and spec.event_type not in event_fields):
        raise ValueError("Unknown event type.")
    names = set(event_fields.get(spec.event_type, kind.model_fields))
    if condition := spec.condition:
        boolean = triggers.field_type(kind=kind, name=condition.field).startswith("boolean")
        if (
            condition.field not in names
            or (boolean != isinstance(condition.value, bool))
            or (boolean and condition.operator == "contains")
        ):
            raise ValueError("Invalid event comparison type.")
    available = tools(registry=registry)
    if (
        tool_names
        and spec.event_type == ScheduleTriggered.type
        and spec.rule == "conditional"
        and not all(sample.tool for sample in spec.cases)
    ):
        raise ValueError("Use the available tool result schema for conditional tool checks.")
    for sample in spec.cases:
        for field in sample.fields:
            if field.name not in names:
                raise ValueError("Unknown event field.")
            expected = triggers.field_type(kind=kind, name=field.name)
            if expected == "unknown" or (field.value is None and expected.endswith("?")):
                continue
            if (
                type(field.value)
                is not {"boolean": bool, "integer": int, "string": str}[expected.rstrip("?")]
            ):
                raise ValueError(f"Wrong event value type for {field.name}.")
        if sample.tool is not None or (tool_names and sample.observation is not None):
            if sample.tool is None or sample.tool not in tool_names or sample.observation is None:
                raise ValueError("Missing tool name or result.")
            tool = available.get(sample.tool)
            if tool is None:
                raise ValueError("Tool contract unavailable.")
            tool.output.validate_json(sample.observation, strict=True)
