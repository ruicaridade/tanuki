from datetime import datetime, timedelta
from uuid import UUID

from tanuki.lib.clock import utc_now
from tanuki.lib.engine.hooks import HookContext
from tanuki.models.subscription import Subscription
from tanuki.plugins.automation.maintenance import queries
from tanuki.plugins.automation.maintenance.events import (
    FailureDetected,
    Incident,
    OutageCheckRequested,
    OutageUpdated,
    RunInspected,
)
from tanuki.plugins.automation.schedules.events import ScheduleTriggered
from tanuki.plugins.automation.schedules.schema import ScheduleTiming
from tanuki.plugins.automation.workflows.events import StepBlocked, StepCompleted
from tanuki.plugins.automation.workflows.queries import find_subscription_for_update
from tanuki.schema.workflow import WorkflowStepRun

WINDOW = timedelta(hours=24)
REPEATED_FAILURES = 3


async def latest(context: HookContext, identifier: UUID) -> OutageUpdated | None:
    pointer = await queries.find_outage(db=context.db, identifier=identifier)
    if pointer:
        event = await context.store.get_event(db=context.db, event_id=pointer)
        if isinstance(event, OutageUpdated):
            return event
    return None


def can_wait(subscription: Subscription, now: datetime) -> bool:
    if subscription.event_type != ScheduleTriggered.type:
        return True
    timing = ScheduleTiming.from_filter(event_filter=subscription.filter)
    return timing.cron is not None and (
        subscription.expires_at is None or timing.next_after(after=now) < subscription.expires_at
    )


async def record(context: HookContext, event: FailureDetected, subscription: Subscription) -> str | None:
    item = event.incident
    identifier = item.revision_id or item.workflow_id
    prior = await latest(context=context, identifier=identifier)
    failed_at = item.run_at or event.occurred_at
    if prior and not prior.failed_runs and failed_at <= prior.through:
        return None
    count = (prior.failed_runs if prior else 0) + 1
    now = utc_now()
    recent = tuple(at for at in (prior.recent if prior else ()) if at > now - WINDOW)
    recent = (*recent, failed_at)
    sent = bool(prior and prior.notified)
    first = prior.first_failure if prior and prior.first_failure else event.id
    repeated = len(recent) >= REPEATED_FAILURES
    notify = (
        sent or count >= REPEATED_FAILURES or repeated or not can_wait(subscription=subscription, now=now)
    )
    if not notify and first == event.id:
        await context.events.emit(
            event=OutageCheckRequested(
                workflow_id=item.workflow_id, revision_id=item.revision_id, first_failure=first
            ),
            delay=max(timedelta(), failed_at + WINDOW - now),
        )
    await context.events.emit(
        event=OutageUpdated(
            correlation_id=identifier,
            incident=item,
            failed_runs=count,
            failed_steps=affected(item=item, prior=prior),
            recent=() if notify else recent,
            first_failure=first,
            through=max(failed_at, prior.through) if prior else failed_at,
            notified=notify,
        )
    )
    if sent or not notify:
        return None
    if repeated and count < REPEATED_FAILURES:
        return message(item=item, reason="Three runs failed in the last 24 hours.")
    unit = "run" if count == 1 else "runs"
    return message(item=item, reason=f"{count} failed {unit}.")


def message(item: Incident, reason: str) -> str:
    if item.behavioural:
        return f"{reason} Review the decision instructions and expected outputs."
    return f"{reason} Check service and delivery receipts. No action was replayed."


def affected(item: Incident, prior: OutageUpdated | None) -> tuple[str, ...]:
    steps = set(prior.failed_steps if prior else ())
    if item.original and item.evidence:
        markers = item.evidence.steps
        blocked = {name for name, state in markers.items() if state.startswith(StepBlocked.type)}
        if blocked:
            steps.update(blocked)
        else:
            missing = next(
                (
                    node.id
                    for node in item.original.steps
                    if node != item.original.trigger and node.id not in markers
                ),
                None,
            )
            if missing is not None:
                steps.add(missing)
    return tuple(sorted(steps))


async def escalate(context: HookContext, prior: OutageUpdated) -> None:
    await context.events.emit(
        event=OutageUpdated(
            correlation_id=prior.chain_id,
            incident=prior.incident,
            first_failure=prior.first_failure,
            failed_runs=prior.failed_runs,
            failed_steps=prior.failed_steps,
            through=prior.through,
            notified=True,
        )
    )


async def resolve(context: HookContext, event: RunInspected) -> None:
    identifier = event.revision_id or event.workflow_id
    if not await find_subscription_for_update(db=context.db, subscription_id=event.workflow_id):
        return
    prior = await latest(context=context, identifier=identifier)
    if not prior or not prior.failed_runs:
        return
    origin = await context.store.get_event(db=context.db, event_id=event.run_id)
    if not origin:
        return
    at = origin.at if isinstance(origin, ScheduleTriggered) and not origin.manual else origin.occurred_at
    if at <= prior.through:
        return
    pending = []
    for name in prior.failed_steps:
        step = WorkflowStepRun(workflow_id=event.workflow_id, run_id=event.run_id, step_id=name)
        if not await context.store.find_event(db=context.db, key=step.key(event_type=StepCompleted.type)):
            pending.append(name)
    if pending and len(pending) == len(prior.failed_steps):
        return
    await context.events.emit(
        event=OutageUpdated(
            correlation_id=identifier,
            incident=prior.incident,
            failed_runs=prior.failed_runs if pending else 0,
            failed_steps=tuple(pending),
            first_failure=prior.first_failure if pending else None,
            recent=prior.recent,
            through=at,
            notified=prior.notified if pending else False,
        )
    )
