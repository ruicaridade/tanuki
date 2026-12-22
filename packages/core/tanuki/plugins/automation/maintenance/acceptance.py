from tanuki.plugins.automation.maintenance.events import Incident
from tanuki.plugins.automation.maintenance.schema import (
    AcceptanceCases,
    ExampleFields,
    Expectations,
    ExpectedEffect,
    Scenario,
)
from tanuki.plugins.automation.schedules.events import ScheduleTriggered
from tanuki.plugins.automation.schedules.schema import ScheduleTiming
from tanuki.plugins.automation.workflows import triggers
from tanuki.plugins.automation.workflows.schema import WorkflowGraph
from tanuki.schema.subscription import SubscriptionCondition, SubscriptionFilter

BRANCHES = 2
SINGLE_DECISION_STEPS = 3
MAX_FIELDS = 20


def boundaries(condition: SubscriptionCondition) -> tuple[str | bool, ...]:
    value = condition.value
    if isinstance(value, bool):
        return value, not value
    if value is None or not value.strip():
        raise ValueError("Missing comparison value.")
    return value, value.swapcase(), value.capitalize(), value + "x", "x" + value


def extend_filter(cases: list[Scenario], condition: SubscriptionCondition) -> None:
    outcomes = {case.outputs for case in cases}
    if {len(output) for output in outcomes} != {0, 1} or (
        any(case.exact for case in cases) and len(outcomes) != BRANCHES
    ):
        raise ValueError("A filter needs one fixed message and silence.")
    positive = next(case for case in cases if case.outputs)
    event_filter = SubscriptionFilter(conditions=[condition])
    for case in cases:
        if (
            case.observation is not None
            or condition.field not in case.fields
            or triggers.accepts(event_filter=event_filter, fields=case.fields) != bool(case.outputs)
        ):
            raise ValueError("Comparison contradicts the supplied examples.")
    if type(positive.fields[condition.field]) is int:
        return
    for value in boundaries(condition=condition):
        fields = {**positive.fields, condition.field: value}
        matches = triggers.accepts(event_filter=event_filter, fields=fields)
        sample = Scenario(fields=fields, outputs=positive.outputs if matches else (), exact=positive.exact)
        if sample not in cases:
            cases.append(sample)


def freeze(spec: AcceptanceCases) -> Expectations:
    if spec.rule == "conditional" and not any(case.boundary for case in spec.cases):
        raise ValueError("Conditional checks need an explicit boundary case.")
    cases = [sample.scenario().model_copy(update={"exact": spec.exact}) for sample in spec.cases]
    outcomes = {case.outputs for case in cases}
    if spec.rule == "unclear" or not any(outcomes):
        raise ValueError("No positive acceptance case.")
    if spec.rule == "unconditional" and (
        len({len(outcome) for outcome in outcomes}) != 1 or (spec.exact and len(outcomes) != 1)
    ):
        raise ValueError("Conflicting unconditional outcomes.")
    if spec.rule != "unconditional" and len(outcomes) < BRANCHES:
        raise ValueError("Conditional rules need both outcomes.")
    for index, case in enumerate(cases):
        if any(
            case.fields == prior.fields
            and case.observation == prior.observation
            and (len(case.outputs) != len(prior.outputs) or (spec.exact and case.outputs != prior.outputs))
            for prior in cases[:index]
        ):
            raise ValueError("Conflicting outcomes for the same input.")
    condition = spec.condition
    if (spec.rule == "filter") != (condition is not None):
        raise ValueError("Specify a comparison only for a filter.")
    if spec.event_type == ScheduleTriggered.type:
        ScheduleTiming(cron=spec.cron, run_at=spec.run_at, timezone=spec.timezone)
        if condition:
            raise ValueError("Timers cannot have event filters.")
    elif spec.cron is not None or spec.run_at is not None:
        raise ValueError("Unexpected timer fields.")
    if condition:
        extend_filter(cases=cases, condition=condition)
    return Expectations(
        event_type=spec.event_type,
        cron=spec.cron,
        timezone=spec.timezone,
        run_at=spec.run_at,
        condition=condition,
        cases=tuple(cases),
    )


def check_holdout(primary: Expectations, holdout: Expectations) -> None:
    if (primary.event_type, primary.cron, primary.timezone, primary.run_at) != (
        holdout.event_type,
        holdout.cron,
        holdout.timezone,
        holdout.run_at,
    ):
        raise ValueError("Independent checks disagree on the source or timing.")
    if primary.exact != holdout.exact:
        raise ValueError("Independent checks disagree on whether the user requires literal wording.")
    for first in primary.cases:
        for second in holdout.cases:
            if (
                first.fields == second.fields
                and first.tool == second.tool
                and first.observation == second.observation
                and (
                    len(first.outputs) != len(second.outputs)
                    or ((first.exact or second.exact) and first.outputs != second.outputs)
                )
            ):
                raise ValueError("Independent checks disagree on the expected result.")


def regression(item: Incident, effect: ExpectedEffect) -> Scenario:
    if not item.evidence or effect.outputs is None:
        raise ValueError("Missing evidence or expected effect.")
    fields = item.evidence.fields
    required = set(effect.decision_fields)
    exact = effect.exact
    for expected in (item.expectations, item.holdout):
        if expected:
            exact |= expected.exact
            if expected.condition:
                required.add(expected.condition.field)
            if not effect.decision_fields:
                for case in expected.cases:
                    required.update(case.fields)
    if item.plan:
        required.update(condition.field for condition in item.plan.filter.conditions)
    if not required or not required.issubset(fields):
        required = set(fields)
    return Scenario(
        fields=fields, decision_fields=tuple(sorted(required)), exact=exact, outputs=effect.outputs
    )


def simplify(item: Incident) -> Incident:
    expected, plan = item.expectations, item.plan
    if not plan or not expected or not expected.condition or not plan.graph:
        return item
    graph = plan.graph
    if (
        plan.event_type != expected.event_type
        or plan.filter.conditions != [expected.condition]
        or len(graph.steps) != SINGLE_DECISION_STEPS
        or len(graph.decisions) != 1
        or len(graph.outputs) != 1
    ):
        return item
    agent, output = graph.decisions[0], graph.outputs[0]
    gate = output.input_conditions.get(agent.id)
    if (
        output.delivery == "origin"
        or not gate
        or gate.operator != "equals"
        or gate.field != "text"
        or not isinstance(gate.value, str)
        or any(case.outputs and case.outputs != (gate.value,) for case in expected.cases)
    ):
        return item
    cases = list(expected.cases)
    for example in agent.examples:
        try:
            fields = ExampleFields.model_validate_json(example.input).root
        except ValueError:
            return item
        matches = triggers.accepts(event_filter=plan.filter, fields=fields)
        if (
            expected.condition.field not in fields
            or len(fields) > MAX_FIELDS
            or matches != (example.expected == gate.value)
        ):
            return item
        sample = Scenario(fields=fields, outputs=(gate.value,) if matches else (), exact=expected.exact)
        if sample not in cases:
            cases.append(sample)
    trigger = graph.trigger.model_copy(update={"text": gate.value})
    direct = WorkflowGraph(
        steps=(trigger, output.model_copy(update={"inputs": (trigger.id,), "input_conditions": {}}))
    )
    return item.model_copy(
        update={
            "plan": plan.model_copy(update={"graph": direct}),
            "candidate": direct,
            "expectations": expected.model_copy(update={"cases": tuple(cases)}),
        }
    )
