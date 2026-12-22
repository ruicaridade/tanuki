from dataclasses import dataclass
from datetime import UTC, datetime, timedelta
from uuid import UUID, uuid7

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.engine.events import EventSink
from tanuki.plugins.automation.maintenance import evidence, queries, verification
from tanuki.plugins.automation.maintenance.events import (
    SETTLED,
    FailureDetected,
    Incident,
    RecoveryEvent,
    RepairApplied,
    RepairDeferred,
    RepairVerified,
    RunCheckRequested,
    RunInspected,
    ScheduleCheckRequested,
)
from tanuki.plugins.automation.maintenance.policy import MaintenancePolicy
from tanuki.plugins.automation.maintenance.reviews import Reviews
from tanuki.plugins.automation.maintenance.schema import EffectComparison, RunEvidence
from tanuki.plugins.automation.schedules.events import ScheduleTriggered, trigger_key
from tanuki.plugins.automation.workflows.events import ActionRequested, StepBlocked, StepReady
from tanuki.plugins.automation.workflows.revisions import SavedWorkflow, WorkflowRevisions
from tanuki.plugins.automation.workflows.runs import WorkflowRuns
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import BotTurnCompleted, BotTurnFailed, BotTurnRequested
from tanuki.schema.events.tanuki import HookFailed

RECENT_REPAIR = timedelta(days=1)


@dataclass(frozen=True, kw_only=True)
class DueRun:
    workflow: SavedWorkflow
    user_id: UUID
    occurrence: str
    origin: Event | None
    at: datetime | None


@dataclass(frozen=True, kw_only=True)
class Problem:
    failure: str
    behavioural: bool = False


class Watchdog:
    def __init__(
        self,
        *,
        db: AsyncSession,
        sink: EventSink,
        policy: MaintenancePolicy,
        reviews: Reviews,
        revisions: WorkflowRevisions,
        runs: WorkflowRuns,
    ) -> None:
        self.db = db
        self.sink = sink
        self.policy = policy
        self.reviews = reviews
        self.revisions = revisions
        self.runs = runs

    async def check_schedule(self, event: ScheduleCheckRequested) -> None:
        origin = await self.sink.store.find_event(
            db=self.db, key=trigger_key(subscription_id=event.subscription_id, at=event.at)
        )
        await self._inspect(workflow_id=event.subscription_id, origin=origin, at=event.at)

    async def check_run(self, event: RunCheckRequested) -> None:
        if event.request_id and await queries.exists_answered_turn(db=self.db, request_id=event.request_id):
            return

        await self._inspect_run(workflow_id=event.workflow_id, run_id=event.run_id)

    async def report_blocked(self, event: StepBlocked) -> None:
        if event.run_id is None:
            return

        cause = (
            await self.sink.store.get_event(db=self.db, event_id=event.causation_id)
            if event.causation_id
            else None
        )
        problem = Problem(failure=f"Step {event.step_id} was blocked.")
        if isinstance(cause, BotTurnCompleted):
            problem = Problem(
                failure=f"Step {event.step_id} returned an undeclared decision label.", behavioural=True
            )
        await self._inspect_run(workflow_id=event.workflow_id, run_id=event.run_id, problem=problem)

    async def report_turn(self, event: BotTurnFailed) -> None:
        source = await self.sink.store.get_event(db=self.db, event_id=event.origin_event_id)
        reason = evidence.redacted(value=event.reason)

        if isinstance(source, StepReady):
            await self._inspect_run(
                workflow_id=source.workflow_id,
                run_id=source.run_id,
                problem=Problem(failure=f"Agent step {source.step_id} failed. {reason}"),
            )
        elif isinstance(source, ScheduleTriggered):
            await self._inspect_run(
                workflow_id=source.subscription_id,
                run_id=source.id,
                problem=Problem(failure=f"The scheduled turn failed. {reason}"),
            )
        elif source and event.causation_id:
            request = await self.sink.store.get_event(db=self.db, event_id=event.causation_id)
            if not isinstance(request, BotTurnRequested) or request.subscription_id is None:
                return

            workflow = await self.revisions.find(workflow_id=request.subscription_id)
            if workflow and workflow.graph:
                await self._inspect_run(
                    workflow_id=workflow.id,
                    run_id=source.id,
                    problem=Problem(failure="The workflow turn failed."),
                )

    async def report_action(self, event: HookFailed) -> None:
        source = await self.sink.store.get_event(db=self.db, event_id=event.event_id)
        if source and source.causation_id and not isinstance(source, ActionRequested):
            source = await self.sink.store.get_event(db=self.db, event_id=source.causation_id)
        if not isinstance(source, ActionRequested):
            return

        step = source.step
        failure = f"Step {step.step_id} failed. Check for external effects before retrying."
        await self._inspect_run(
            workflow_id=step.workflow_id, run_id=step.run_id, problem=Problem(failure=failure)
        )

    async def _inspect_run(self, workflow_id: UUID, run_id: UUID, problem: Problem | None = None) -> None:
        origin = await self.sink.store.get_event(db=self.db, event_id=run_id)
        if origin is not None:
            await self._inspect(workflow_id=workflow_id, origin=origin, problem=problem)

    async def _inspect(
        self,
        workflow_id: UUID,
        origin: Event | None,
        at: datetime | None = None,
        problem: Problem | None = None,
    ) -> None:
        run = await self._find_due(workflow_id=workflow_id, origin=origin, at=at)
        if run is None:
            return

        problem = problem or await self._unfinished(run=run)
        workflow = run.workflow
        if not await self.reviews.allowed(
            bot_id=workflow.bot_id, user_id=run.user_id, graph=workflow.graph
        ) or not await self.revisions.find(workflow_id=workflow_id, lock=True):
            return

        last = await self.reviews.current(workflow_id=workflow_id)
        settled = last if isinstance(last, SETTLED) else None
        observed = await self._observe(run=run) if problem or settled else None
        comparison = None
        if problem is None and settled and observed and run.origin:
            verdict = await self._judge(run=run, origin=run.origin, review=settled, observed=observed)
            if isinstance(verdict, Problem):
                problem = verdict
            else:
                comparison = verdict

        if problem is not None:
            await self._report_failure(run=run, problem=problem, observed=observed, last=last)
        elif run.origin is not None:
            await self.sink.emit(
                event=RunInspected(
                    key=f"{RunInspected.type}:{workflow.id}:{run.occurrence}",
                    workflow_id=workflow.id,
                    family_id=workflow.family_id,
                    bot_id=workflow.bot_id,
                    user_id=run.user_id,
                    title=workflow.title,
                    revision_id=workflow.revision_id,
                    run_id=run.origin.id,
                    occurrence=run.occurrence,
                    priority=_audit_priority(
                        workflow=workflow, origin=run.origin, review=settled, observed=observed
                    ),
                    comparison=comparison,
                )
            )

    async def _find_due(self, workflow_id: UUID, origin: Event | None, at: datetime | None) -> DueRun | None:
        workflow = await self.revisions.find(workflow_id=workflow_id)
        if workflow is None or workflow.draft or workflow.expired or workflow.user_id is None:
            return None

        if workflow.event_type != (origin.type if origin else ScheduleTriggered.type):
            return None

        if isinstance(origin, ScheduleTriggered) and not origin.manual:
            at = origin.at.astimezone(UTC)

        if at is not None:
            occurrence = at.isoformat()
        elif origin is not None:
            occurrence = str(origin.id)
        else:
            return None

        return DueRun(
            workflow=workflow, user_id=workflow.user_id, occurrence=occurrence, origin=origin, at=at
        )

    async def _unfinished(self, run: DueRun) -> Problem | None:
        if run.origin is None:
            return Problem(failure="The scheduled trigger was not recorded.")

        if run.workflow.graph is None:
            completed = await queries.exists_completed_turn(
                db=self.db, run_id=run.origin.id, subscription_id=run.workflow.id
            )
            return None if completed else Problem(failure="The scheduled turn did not complete.")

        pending = await self.runs.unfinished(workflow=run.workflow, run_id=run.origin.id)
        if pending is None:
            return None

        return Problem(
            failure=f"Completion was not confirmed for step {pending}. Check delivery before retrying."
        )

    async def _observe(self, run: DueRun) -> RunEvidence:
        if run.origin is None:
            return RunEvidence(trigger=run.workflow.event_type)

        return evidence.collect(trace=await self.runs.trace(workflow=run.workflow, origin=run.origin))

    async def _judge(
        self, run: DueRun, origin: Event, review: RecoveryEvent, observed: RunEvidence
    ) -> Problem | EffectComparison | None:
        if origin.occurred_at <= review.occurred_at:
            return None

        graph = run.workflow.graph
        incident = review.incident
        case = (
            evidence.matching_case(origin=origin, incident=incident, observed=observed, graph=graph)
            if graph
            else None
        )
        if case:
            comparison = verification.compare(case=case, actual=observed.outputs)
            if comparison is False:
                return Problem(
                    failure="Actual delivery differed from a frozen source case.", behavioural=True
                )

            if isinstance(comparison, EffectComparison) and not any(
                prior.case == case and prior.actual == observed.outputs for prior in incident.accepted
            ):
                return comparison

        await self.reviews.confirm(review=review, case=case, observed=observed, run_id=origin.id)
        return None

    async def _report_failure(
        self, run: DueRun, problem: Problem, observed: RunEvidence | None, last: RecoveryEvent | None
    ) -> None:
        reopened = isinstance(last, (RepairApplied, RepairDeferred)) and self.policy.cooling(event=last)
        incident = Incident.about(
            workflow=run.workflow, user_id=run.user_id, occurrence=run.occurrence, failure=problem.failure
        )
        await self.sink.emit(
            event=FailureDetected(
                key=f"workflows.failure:{run.workflow.id}:{run.occurrence}",
                correlation_id=last.chain_id if last and reopened else uuid7(),
                incident=incident.model_copy(
                    update={
                        "run_at": run.at or (run.origin.occurred_at if run.origin else None),
                        "behavioural": problem.behavioural,
                        "evidence": observed,
                    }
                ),
            )
        )


def _audit_priority(
    workflow: SavedWorkflow, origin: Event, review: RecoveryEvent | None, observed: RunEvidence | None
) -> int:
    if (
        observed is None
        or review is None
        or workflow.graph is None
        or not workflow.graph.decisions
        or isinstance(origin, ScheduleTriggered)
        or origin.occurred_at <= review.occurred_at
        or evidence.matching_case(
            origin=origin, incident=review.incident, observed=observed, graph=workflow.graph
        )
    ):
        return 0

    recent = (
        isinstance(review, (RepairApplied, RepairVerified))
        and origin.occurred_at - review.occurred_at < RECENT_REPAIR
    )
    return 1 + int(not observed.outputs) + int(recent)
