import re
from datetime import timedelta

from tanuki.plugins.automation.maintenance.events import Incident
from tanuki.plugins.automation.maintenance.schema import RunEvidence, Scenario
from tanuki.plugins.automation.schedules.events import ScheduleTriggered
from tanuki.plugins.automation.schedules.schema import ScheduleTiming
from tanuki.plugins.automation.workflows.events import StepBlocked, StepCompleted
from tanuki.plugins.automation.workflows.runs import RunTrace, StepOutcome
from tanuki.plugins.automation.workflows.schema import WorkflowGraph
from tanuki.schema.events.base import Event

REDACTED = "[redacted]"
SENSITIVE = re.compile(
    r"(?i)bearer |password|authorization|private.key|api.key|secret|token|cookie|https?://[^ ]+\?"
)
MAX_TEXT = 500


def redacted(value: str) -> str:
    return REDACTED if SENSITIVE.search(value) else value[:MAX_TEXT]


def collect(trace: RunTrace) -> RunEvidence:
    delivered = [step for step in trace.steps if step.delivers]
    return RunEvidence(
        trigger=trace.trigger,
        complete=all(
            _intact(value=key) and (not isinstance(value, str) or _intact(value=value))
            for key, value in trace.fields.items()
        ),
        matched=trace.matched,
        fields={
            key: redacted(value=value) if isinstance(value, str) else value
            for key, value in trace.fields.items()
            if _intact(value=key)
        },
        steps={step.step_id: _state(step=step) for step in trace.steps},
        outputs=tuple(redacted(value=step.text) for step in delivered),
        receipts=tuple(f"{step.step_id} {step.receipt}" for step in delivered if step.receipt is not None),
    )


def confirms(evidence: RunEvidence) -> bool:
    return evidence.complete and evidence.matched is True and len(evidence.receipts) == len(evidence.outputs)


def blocked_steps(evidence: RunEvidence) -> list[str]:
    return [name for name, state in evidence.steps.items() if state.startswith(StepBlocked.type)]


def recovered(incident: Incident, observed: RunEvidence, case: Scenario | None) -> bool:
    failed = incident.evidence
    if not failed or not confirms(evidence=observed):
        return False

    blocked = blocked_steps(evidence=failed)
    if any(not observed.steps.get(name, "").startswith(StepCompleted.type) for name in blocked):
        return False

    if case:
        return _same_decision(incident=incident, observed=failed, case=case)

    return bool(blocked and observed.receipts) and failed.fields == observed.fields


def matching_case(
    origin: Event, incident: Incident, observed: RunEvidence, graph: WorkflowGraph
) -> Scenario | None:
    if not incident.expectations:
        return None

    if isinstance(origin, ScheduleTriggered):
        return _timer_case(origin=origin, incident=incident)

    return next(
        (
            case
            for case in incident.known_cases
            if case.observation is None
            and (case.fields or graph.direct)
            and _same_decision(incident=incident, observed=observed, case=case)
        ),
        None,
    )


def _timer_case(origin: ScheduleTriggered, incident: Incident) -> Scenario | None:
    expected = incident.expectations
    cases = incident.known_cases
    if not expected or origin.manual or any(case.observation is not None for case in cases):
        return None

    timing = ScheduleTiming(cron=expected.cron, run_at=expected.run_at, timezone=expected.timezone)
    if timing.next_after(after=origin.at - timedelta(seconds=1)) != origin.at:
        return None

    return cases[0] if len({case.outputs for case in cases}) == 1 else None


def _same_decision(incident: Incident, observed: RunEvidence, case: Scenario) -> bool:
    required = set(case.decision_fields or case.fields)
    if incident.plan:
        required.update(condition.field for condition in incident.plan.filter.conditions)

    return all(
        key in observed.fields
        and key in case.fields
        and type(observed.fields[key]) is type(case.fields[key])
        and observed.fields[key] == case.fields[key]
        for key in required
    )


def _intact(value: str) -> bool:
    return redacted(value=value) == value


def _state(step: StepOutcome) -> str:
    return f"{step.state} {redacted(value=step.text)}" if step.text else step.state
