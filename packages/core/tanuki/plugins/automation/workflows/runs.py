from collections.abc import Iterable
from dataclasses import dataclass
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.engine.events import EventSink
from tanuki.plugins.automation.workflows import queries, triggers
from tanuki.plugins.automation.workflows.events import (
    ActionRequested,
    NotificationDelivered,
    StepBlocked,
    StepCompleted,
    StepSkipped,
)
from tanuki.plugins.automation.workflows.revisions import SavedWorkflow
from tanuki.plugins.automation.workflows.schema import OutputStep, TriggerStep, WorkflowStep
from tanuki.queries.subscription import find_subscription
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import BotTurnCompleted, BotTurnFailed
from tanuki.schema.workflow import TimedTrigger, WorkflowStepRun


@dataclass(frozen=True, kw_only=True)
class StepOutcome:
    step_id: str
    state: str
    text: str = ""
    receipt: str | None = None
    delivers: bool = False


@dataclass(frozen=True, kw_only=True)
class RunTrace:
    trigger: str
    matched: bool
    fields: dict[str, str | int | bool | None]
    steps: tuple[StepOutcome, ...]


class WorkflowRuns:
    def __init__(self, *, db: AsyncSession, sink: EventSink) -> None:
        self.db = db
        self.sink = sink

    async def confirmed(self, workflow_id: UUID, run_id: UUID, step_ids: Iterable[str]) -> set[str]:
        keys = {
            WorkflowStepRun(workflow_id=workflow_id, run_id=run_id, step_id=step_id).key(
                event_type=StepCompleted.type
            ): step_id
            for step_id in step_ids
        }
        return {keys[key] for key in await queries.list_event_keys(db=self.db, keys=list(keys))}

    async def unfinished(self, workflow: SavedWorkflow, run_id: UUID) -> str | None:
        if workflow.graph is None:
            return None

        keys = {
            WorkflowStepRun(workflow_id=workflow.id, run_id=run_id, step_id=step.id).key(
                event_type=kind.type
            ): step.id
            for step in workflow.graph.steps
            if not isinstance(step, TriggerStep)
            for kind in (StepCompleted, StepSkipped)
        }
        finished = {keys[key] for key in await queries.list_event_keys(db=self.db, keys=list(keys))}
        return next((step_id for step_id in keys.values() if step_id not in finished), None)

    async def trace(self, workflow: SavedWorkflow, origin: Event) -> RunTrace:
        fields = triggers.values(event=origin)
        if isinstance(origin, TimedTrigger):
            fields |= {
                "cron": origin.cron,
                "at": origin.at.isoformat(),
                "timezone": origin.timezone,
                "manual": origin.manual,
            }
        live = await find_subscription(db=self.db, subscription_id=workflow.id)
        outcomes = [
            await self._outcome(workflow_id=workflow.id, run_id=origin.id, step=step)
            for step in (workflow.graph.steps if workflow.graph else ())
        ]
        return RunTrace(
            trigger=origin.type,
            matched=isinstance(origin, TimedTrigger)
            or (live is not None and triggers.matches(event=origin, subscription=live)),
            fields=fields,
            steps=tuple(outcome for outcome in outcomes if outcome is not None),
        )

    async def _outcome(self, workflow_id: UUID, run_id: UUID, step: WorkflowStep) -> StepOutcome | None:
        run = WorkflowStepRun(workflow_id=workflow_id, run_id=run_id, step_id=step.id)
        for kind in (StepBlocked, StepSkipped, StepCompleted):
            marker = await self.sink.store.find_event(db=self.db, key=run.key(event_type=kind.type))
            if isinstance(marker, StepCompleted):
                return await self._completed(run=run, step=step, marker=marker)
            if isinstance(marker, StepBlocked):
                return StepOutcome(step_id=step.id, state=marker.type, text=await self._reason(marker=marker))
            if marker is not None:
                return StepOutcome(step_id=step.id, state=marker.type)
        return None

    async def _completed(
        self, run: WorkflowStepRun, step: WorkflowStep, marker: StepCompleted
    ) -> StepOutcome:
        source = await self.sink.store.get_event(db=self.db, event_id=marker.result_id)
        text = source.text if isinstance(source, BotTurnCompleted) else ""
        if marker.result is not None:
            text = marker.result.text
        if not isinstance(step, OutputStep):
            return StepOutcome(step_id=step.id, state=marker.type, text=text)

        if step.delivery == "notification":
            source = await self.sink.store.find_event(
                db=self.db, key=run.key(event_type=NotificationDelivered.type)
            )
        delivered = source is not None and not isinstance(source, ActionRequested)
        return StepOutcome(
            step_id=step.id,
            state=marker.type,
            text=text,
            receipt=f"{source.type} {source.id}" if source is not None and delivered else None,
            delivers=True,
        )

    async def _reason(self, marker: StepBlocked) -> str:
        cause = (
            await self.sink.store.get_event(db=self.db, event_id=marker.causation_id)
            if marker.causation_id
            else None
        )
        if isinstance(cause, BotTurnCompleted):
            return cause.text
        return cause.reason if isinstance(cause, BotTurnFailed) else ""
