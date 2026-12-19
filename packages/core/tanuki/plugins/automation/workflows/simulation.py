from graphlib import TopologicalSorter

from pydantic import JsonValue

from tanuki.plugins.automation.workflows import routing
from tanuki.plugins.automation.workflows.schema import (
    ConnectionCondition,
    OutputStep,
    SimulationCase,
    SimulationCreate,
    SimulationDetail,
    SimulationResult,
    SimulationRun,
    TriggerStep,
    WorkflowGraph,
)
from tanuki.schema.workflow import WorkflowResult

MAX_PROBES = 32


def _probe(condition: ConnectionCondition) -> SimulationResult:
    value: JsonValue = condition.value
    if condition.operator == "exists":
        value = True
    if isinstance(value, (int, float)):
        if condition.operator == "greater_than":
            value += 1
        elif condition.operator == "less_than":
            value -= 1
    if condition.field is not None and condition.field.startswith("data"):
        for key in reversed(condition.field.split(".")[1:]):
            value = {key: value}
        return SimulationResult(data=value)
    return SimulationResult(text=str(value))


def _samples(graph: WorkflowGraph) -> list[SimulationCase]:
    samples = [SimulationCase(name="Empty results")]
    for step in graph.steps:
        if isinstance(step, TriggerStep):
            continue
        for source, condition in step.input_conditions.items():
            if condition.value is None and condition.operator != "exists":
                continue
            samples.append(
                SimulationCase(name=f"{source} → {step.id}", results={source: _probe(condition=condition)})
            )
            if len(samples) >= MAX_PROBES:
                return samples
    return samples


def _run(graph: WorkflowGraph, case: SimulationCase, order: tuple[str, ...]) -> SimulationRun:
    nodes = {step.id: step for step in graph.steps}
    results: dict[str, WorkflowResult] = {}
    skipped: set[str] = set()
    blocked: set[str] = set()
    outputs: list[str] = []
    for identifier in order:
        step = nodes[identifier]
        if not isinstance(step, TriggerStep):
            if blocked.intersection(step.inputs):
                blocked.add(identifier)
                continue
            if not any(
                source in results
                and (
                    source not in step.input_conditions
                    or routing.matches(
                        graph=graph,
                        source=source,
                        condition=step.input_conditions[source],
                        result=results[source],
                    )
                )
                for source in step.inputs
            ):
                skipped.add(identifier)
                continue
        if identifier in case.blocked:
            blocked.add(identifier)
            continue
        if isinstance(step, OutputStep):
            outputs.append(identifier)
        sample = case.results.get(identifier, SimulationResult())
        results[identifier] = WorkflowResult(text=sample.text, data=sample.data)
    return SimulationRun(
        name=case.name, ran=list(results), skipped=sorted(skipped), blocked=sorted(blocked), outputs=outputs
    )


def simulate(request: SimulationCreate) -> SimulationDetail:
    graph = request.graph
    topology = TopologicalSorter[str]()
    errors: list[str] = []
    for step in graph.steps:
        if isinstance(step, TriggerStep):
            topology.add(step.id)
            continue
        topology.add(step.id, *step.inputs)
        if (
            isinstance(step, OutputStep)
            and step.input_conditions
            and set(step.inputs) != set(step.input_conditions)
        ):
            errors.append(
                f"{step.id} has an unconditional input that bypasses its condition. "
                "Gate every input or use one conditional input."
            )
    order = tuple(topology.static_order())
    runs: list[SimulationRun] = []
    for case in request.cases or _samples(graph=graph):
        if (set(case.results) | set(case.blocked)) - set(order):
            errors.append(f"{case.name} references an unknown step.")
            continue
        run = _run(graph=graph, case=case, order=order)
        runs.append(run)
        if case.expected_outputs is not None and set(case.expected_outputs) != set(run.outputs):
            errors.append(f"{case.name} expected {case.expected_outputs} but reached {run.outputs}.")
    return SimulationDetail(runs=runs, errors=errors)
