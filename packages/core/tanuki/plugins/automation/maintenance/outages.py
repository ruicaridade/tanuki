from datetime import timedelta
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.clock import utc_now
from tanuki.lib.engine.events import EventSink
from tanuki.plugins.automation.maintenance import evidence, queries, timers
from tanuki.plugins.automation.maintenance.events import (
    FailureDetected,
    Incident,
    OutageCheckRequested,
    OutageUpdated,
    RunInspected,
)
from tanuki.plugins.automation.maintenance.notices import attention_needed
from tanuki.plugins.automation.maintenance.reviews import Reviews
from tanuki.plugins.automation.schedules.events import ScheduleTriggered
from tanuki.plugins.automation.workflows.revisions import WorkflowRevisions
from tanuki.plugins.automation.workflows.runs import WorkflowRuns

WINDOW = timedelta(hours=24)
REPEATED_FAILURES = 3


class Outages:
    def __init__(
        self,
        *,
        db: AsyncSession,
        sink: EventSink,
        reviews: Reviews,
        revisions: WorkflowRevisions,
        runs: WorkflowRuns,
    ) -> None:
        self.db = db
        self.sink = sink
        self.reviews = reviews
        self.revisions = revisions
        self.runs = runs

    async def latest(self, identifier: UUID) -> OutageUpdated | None:
        pointer = await queries.find_outage(db=self.db, identifier=identifier)
        event = await self.sink.store.get_event(db=self.db, event_id=pointer) if pointer else None
        return event if isinstance(event, OutageUpdated) else None

    async def record(self, event: FailureDetected) -> None:
        incident = event.incident
        workflow = await self.reviews.find_current(incident=incident)
        if workflow is None:
            return

        identifier = incident.revision_id or incident.workflow_id
        prior = await self.latest(identifier=identifier)
        failed_at = incident.run_at or event.occurred_at
        if prior and not prior.failed_runs and failed_at <= prior.through:
            return

        now = utc_now()
        count = (prior.failed_runs if prior else 0) + 1
        recent = (*(at for at in (prior.recent if prior else ()) if at > now - WINDOW), failed_at)
        repeated = len(recent) >= REPEATED_FAILURES
        informed = prior is not None and prior.notified
        notify = (
            informed
            or count >= REPEATED_FAILURES
            or repeated
            or not timers.runs_again(workflow=workflow, now=now)
        )
        first = prior.first_failure if prior and prior.first_failure else event.id

        if not notify and first == event.id:
            await self.sink.emit(
                event=OutageCheckRequested(
                    workflow_id=incident.workflow_id, revision_id=incident.revision_id, first_failure=first
                ),
                delay=max(timedelta(), failed_at + WINDOW - now),
            )
        await self.sink.emit(
            event=OutageUpdated(
                correlation_id=identifier,
                incident=incident,
                failed_runs=count,
                failed_steps=_affected(incident=incident, prior=prior),
                recent=() if notify else recent,
                first_failure=first,
                through=max(failed_at, prior.through) if prior else failed_at,
                notified=notify,
            )
        )

        if notify and not informed:
            summary = f"{count} failed {'run' if count == 1 else 'runs'}."
            if repeated and count < REPEATED_FAILURES:
                summary = "Three runs failed in the last 24 hours."
            await self._notify(incident=incident, summary=summary)

    async def escalate(self, event: OutageCheckRequested) -> None:
        workflow = await self.revisions.find(workflow_id=event.workflow_id, lock=True)
        if workflow is None or workflow.revision_id != event.revision_id:
            return

        prior = await self.latest(identifier=event.revision_id or event.workflow_id)
        if (
            prior is None
            or prior.first_failure != event.first_failure
            or prior.notified
            or not prior.failed_runs
            or await self.reviews.find_current(incident=prior.incident) is None
        ):
            return

        await self.sink.emit(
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
        await self._notify(
            incident=prior.incident,
            summary="No recovery was confirmed within 24 hours.",
            failure_id=event.first_failure,
        )

    async def resolve(self, event: RunInspected) -> None:
        if not await self.revisions.find(workflow_id=event.workflow_id, lock=True):
            return

        identifier = event.revision_id or event.workflow_id
        prior = await self.latest(identifier=identifier)
        origin = await self.sink.store.get_event(db=self.db, event_id=event.run_id)
        if not prior or not prior.failed_runs or not origin:
            return

        at = origin.at if isinstance(origin, ScheduleTriggered) and not origin.manual else origin.occurred_at
        if at <= prior.through:
            return

        confirmed = await self.runs.confirmed(
            workflow_id=event.workflow_id, run_id=event.run_id, step_ids=prior.failed_steps
        )
        pending = tuple(name for name in prior.failed_steps if name not in confirmed)
        if pending and not confirmed:
            return

        await self.sink.emit(
            event=OutageUpdated(
                correlation_id=identifier,
                incident=prior.incident,
                failed_runs=prior.failed_runs if pending else 0,
                failed_steps=pending,
                first_failure=prior.first_failure if pending else None,
                recent=prior.recent,
                through=at,
                notified=prior.notified if pending else False,
            )
        )

    async def _notify(self, incident: Incident, summary: str, failure_id: UUID | None = None) -> None:
        advice = (
            "Review the decision instructions and expected outputs."
            if incident.behavioural
            else "Check service and delivery receipts. No action was replayed."
        )
        await self.sink.emit(
            event=attention_needed(
                incident=incident, reason=f"{summary} {advice}", outage=True, failure_id=failure_id
            )
        )


def _affected(incident: Incident, prior: OutageUpdated | None) -> tuple[str, ...]:
    steps = set(prior.failed_steps if prior else ())
    if incident.original and incident.evidence:
        observed = incident.evidence.steps
        missing = [
            step.id
            for step in incident.original.steps
            if step != incident.original.trigger and step.id not in observed
        ]
        steps.update(evidence.blocked_steps(evidence=incident.evidence) or missing[:1])
    return tuple(sorted(steps))
