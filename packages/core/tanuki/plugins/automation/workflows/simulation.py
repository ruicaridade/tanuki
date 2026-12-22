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


def _run(graph: WorkflowGraph, case: SimulationCase) -> SimulationRun:
    results: dict[str, WorkflowResult] = {}
    skipped: set[str] = set()
    blocked: set[str] = set()
    outputs: list[str] = []
    for step in graph.ordered:
        if not isinstance(step, TriggerStep):
            if blocked.intersection(step.inputs):
                blocked.add(step.id)
                continue
            if not routing.inputs(graph=graph, step=step, results=results):
                skipped.add(step.id)
                continue
        if step.id in case.blocked:
            blocked.add(step.id)
            continue
        if isinstance(step, OutputStep):
            outputs.append(step.id)
        sample = case.results.get(step.id, SimulationResult())
        results[step.id] = WorkflowResult(text=sample.text, data=sample.data)
    return SimulationRun(
        name=case.name, ran=list(results), skipped=sorted(skipped), blocked=sorted(blocked), outputs=outputs
    )


def simulate(request: SimulationCreate) -> SimulationDetail:
    graph = request.graph
    known = {step.id for step in graph.steps}
    errors = [
        f"{step.id} has an unconditional input that bypasses its condition. "
        "Gate every input or use one conditional input."
        for step in graph.outputs
        if step.input_conditions and set(step.inputs) != set(step.input_conditions)
    ]
    runs: list[SimulationRun] = []
    for case in request.cases or _samples(graph=graph):
        if (set(case.results) | set(case.blocked)) - known:
            errors.append(f"{case.name} references an unknown step.")
            continue
        run = _run(graph=graph, case=case)
        runs.append(run)
        if case.expected_outputs is not None and set(case.expected_outputs) != set(run.outputs):
            errors.append(f"{case.name} expected {case.expected_outputs} but reached {run.outputs}.")
    return SimulationDetail(runs=runs, errors=errors)
