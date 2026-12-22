import json
from graphlib import TopologicalSorter

from tanuki.plugins.automation.maintenance.events import Incident, ScenarioRequested
from tanuki.plugins.automation.maintenance.schema import EffectComparison, Expectations, Scenario
from tanuki.plugins.automation.schedules.events import ScheduleTriggered
from tanuki.plugins.automation.schedules.schema import ScheduleTiming
from tanuki.plugins.automation.workflows import routing, triggers
from tanuki.plugins.automation.workflows.schema import (
    AgentStep,
    Automation,
    CodeStep,
    TriggerStep,
    WorkflowGraph,
)
from tanuki.schema.workflow import WorkflowInput, WorkflowInvocation, WorkflowResult, WorkflowStepRun


def approval(base: Automation, plan: Automation) -> str | None:
    if base.event_type != plan.event_type:
        return "Changing the source needs approval."
    if base.filter != plan.filter:
        if plan.event_type == ScheduleTriggered.type:
            old = ScheduleTiming.from_filter(event_filter=base.filter)
            new = ScheduleTiming.from_filter(event_filter=plan.filter)
            if (
                old.timezone != new.timezone
                or (old.cron is None) != (new.cron is None)
                or (
                    old.cron is not None
                    and new.cron is not None
                    and not all(
                        left == right or (left.isdecimal() and right.isdecimal())
                        for left, right in zip(old.cron.split(), new.cron.split(), strict=True)
                    )
                )
            ):
                return "The proposed timer may increase frequency."
        elif base.filter.in_conversation != plan.filter.in_conversation or any(
            condition not in plan.filter.conditions for condition in base.filter.conditions
        ):
            return "The proposed filter can admit new events."
    return graph_approval(base=base, plan=plan)


def graph_approval(base: Automation, plan: Automation) -> str | None:
    before, after = base.graph, plan.graph
    if not before or not after:
        if before != after or base.instruction != plan.instruction:
            return "A tool-enabled turn may access data or perform additional actions."
        return None
    return graph_scope(before=before, after=after)


def graph_scope(before: WorkflowGraph, after: WorkflowGraph) -> str | None:
    if before.code_steps or after.code_steps:
        return "Code execution requires review."
    if sorted((o.delivery, o.plugin, o.target, o.title) for o in before.outputs) != sorted(
        (o.delivery, o.plugin, o.target, o.title) for o in after.outputs
    ):
        return "Delivery scope changed."
    if before != after and any(o.delivery in {"plugin", "origin"} for o in after.outputs):
        return "External delivery behaviour changed."
    if sorted(a.bot_id for a in before.agents) != sorted(a.bot_id for a in after.agents):
        return "Participants or model call counts changed."
    if before != after and any(not a.examples for a in (*before.agents, *after.agents)):
        return "A tool-enabled step or its inputs changed."
    return None


def timing(plan: Automation, expected: Expectations) -> str:
    if plan.event_type != expected.event_type:
        return f"Expected source {expected.event_type}, found {plan.event_type}."
    if plan.event_type == ScheduleTriggered.type:
        actual = ScheduleTiming.from_filter(event_filter=plan.filter)
        if (actual.cron, actual.timezone, actual.run_at) != (
            expected.cron,
            expected.timezone,
            expected.run_at,
        ):
            return f"Incorrect timer. Expected {expected.cron or expected.run_at} in {expected.timezone}."
    return ""


def compare(case: Scenario, actual: tuple[str, ...], index: int = 0) -> bool | EffectComparison:
    if sorted(actual) == sorted(case.outputs):
        return True
    if case.exact or len(actual) != len(case.outputs):
        return False
    return EffectComparison(case=case, actual=actual, index=index)


def scenario(
    item: Incident, plan: Automation, case: Scenario, index: int
) -> str | ScenarioRequested | EffectComparison:
    sample = json.dumps({"event": plan.event_type, **case.fields}, ensure_ascii=False)
    if case.observation is not None:
        if case.tool is not None:
            sample += f"\nSynthetic tool result for {case.tool}: {case.observation}"
        else:
            sample += "\nSynthetic tool result: " + json.dumps(case.observation, ensure_ascii=False)
    actual: list[str] = []
    graph = plan.graph
    if plan.event_type != ScheduleTriggered.type and not triggers.accepts(
        event_filter=plan.filter, fields=case.fields
    ):
        return f"Filter excluded required case {index + 1}: {sample}." if case.outputs else ""
    if not graph:
        if plan.instruction is None:
            return "Missing scheduled instruction."
        if not item.observed:
            return ScenarioRequested(incident=item, index=index, instruction=plan.instruction, sample=sample)
        actual.extend(item.observed)
    else:
        result = graph_case(item=item, graph=graph, index=index, sample=sample)
        if not isinstance(result, list):
            return result
        actual = result
    comparison = compare(case=case, actual=tuple(actual), index=index)
    if comparison is False:
        return f"Case {index + 1} on {sample[:350]} expected {case.outputs!r}, got {str(actual)[:350]}."
    return comparison if isinstance(comparison, EffectComparison) else ""


def graph_case(
    item: Incident, graph: WorkflowGraph, index: int, sample: str
) -> list[str] | str | ScenarioRequested:
    actual: list[str] = []
    observation = iter(item.observed)
    nodes = {step.id: step for step in graph.steps}
    topology = TopologicalSorter(
        {step.id: () if isinstance(step, TriggerStep) else step.inputs for step in graph.steps}
    )
    results: dict[str, WorkflowResult] = {}
    for identifier in topology.static_order():
        node = nodes[identifier]
        if isinstance(node, TriggerStep):
            results[identifier] = WorkflowResult(text=node.text or sample)
            continue
        inputs = tuple(
            WorkflowInput(step_id=source, result=results[source])
            for source in node.inputs
            if source in results
            and (
                source not in node.input_conditions
                or routing.matches(
                    graph=graph,
                    source=source,
                    condition=node.input_conditions[source],
                    result=results[source],
                )
            )
        )
        if not inputs:
            continue
        invocation = WorkflowInvocation(
            step=WorkflowStepRun(workflow_id=item.workflow_id, run_id=item.workflow_id, step_id=identifier),
            inputs=inputs,
        )
        if isinstance(node, AgentStep):
            answer = next(observation, None)
            if answer is None:
                return ScenarioRequested(
                    incident=item,
                    index=index,
                    instruction=node.instruction,
                    sample=invocation.text(structured=True),
                )
            if node.examples and answer not in {example.expected for example in node.examples}:
                return f"Invalid decision label on {identifier}: {answer[:200]!r}."
            results[identifier] = WorkflowResult(text=answer)
        elif isinstance(node, CodeStep):
            return "Cannot establish behaviour of executable code in a model-only simulation."
        else:
            actual.append(invocation.text())
            results[identifier] = invocation.result()
    return actual
