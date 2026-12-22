import re
from dataclasses import dataclass
from datetime import UTC, datetime, timedelta
from uuid import UUID, uuid7

from tanuki.lib.clock import utc_now
from tanuki.lib.engine.hooks import HookContext
from tanuki.models.subscription import Subscription
from tanuki.plugins.automation.maintenance import queries, verification
from tanuki.plugins.automation.maintenance.events import (
    FailureDetected,
    Incident,
    MaintenanceChecked,
    RecoveryEvent,
    RepairApplied,
    RepairDeferred,
    RepairExhausted,
    RepairVerified,
    RunHealthy,
    RunInspected,
    VerificationInconclusive,
    WorkflowActivated,
)
from tanuki.plugins.automation.maintenance.schema import EffectComparison, RunEvidence, Scenario
from tanuki.plugins.automation.schedules.events import ScheduleTriggered, trigger_key
from tanuki.plugins.automation.schedules.schema import ScheduleTiming
from tanuki.plugins.automation.workflows import triggers
from tanuki.plugins.automation.workflows.events import (
    ActionRequested,
    NotificationDelivered,
    StepBlocked,
    StepCompleted,
    StepReady,
    StepSkipped,
)
from tanuki.plugins.automation.workflows.models import WorkflowRevision
from tanuki.plugins.automation.workflows.queries import (
    find_definition,
    find_revision,
    find_subscription_for_update,
)
from tanuki.plugins.automation.workflows.schema import (
    Automation,
    OutputStep,
    TriggerStep,
    WorkflowCreate,
    WorkflowGraph,
)
from tanuki.proto import BotAccessProtocol
from tanuki.queries.bot import find_bot_by_id
from tanuki.queries.control import find_control
from tanuki.queries.subscription import find_subscription
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import BotTurnCompleted, BotTurnFailed, BotTurnRequested
from tanuki.schema.workflow import WorkflowStepRun

REVIEWABLE = (
    MaintenanceChecked,
    WorkflowActivated,
    RepairApplied,
    RepairDeferred,
    RepairExhausted,
    RunHealthy,
    RepairVerified,
    VerificationInconclusive,
)


async def _unfinished(
    context: HookContext, graph: WorkflowGraph, workflow_id: UUID, run_id: UUID
) -> str | None:
    markers: dict[str, str] = {}
    for item in graph.steps:
        if isinstance(item, TriggerStep):
            continue
        step = WorkflowStepRun(workflow_id=workflow_id, run_id=run_id, step_id=item.id)
        for kind in (StepCompleted, StepSkipped):
            markers[step.key(event_type=kind.type)] = item.id

    found = await queries.list_run_markers(db=context.db, keys=list(markers))
    finished = {markers[key] for key in found}
    return next((name for name in markers.values() if name not in finished), None)


async def _problem(
    context: HookContext, graph: WorkflowGraph | None, workflow_id: UUID, origin: Event | None
) -> str | None:
    if origin is None:
        return "The scheduled trigger was not recorded."
    if graph:
        pending = await _unfinished(context=context, graph=graph, workflow_id=workflow_id, run_id=origin.id)
        if pending is None:
            return None
        return f"Completion was not confirmed for step {pending}. Check delivery before retrying."
    if await queries.exists_completed_turn(db=context.db, run_id=origin.id, subscription_id=workflow_id):
        return None
    return "The scheduled turn did not complete."


async def allowed(
    context: HookContext, access: BotAccessProtocol, bot_id: UUID, user_id: UUID, graph: WorkflowGraph | None
) -> bool:
    identifiers = {bot_id}
    if graph:
        identifiers.update(agent.bot_id for agent in graph.agents)
    for identifier in identifiers:
        policy = await find_control(db=context.db, bot_id=identifier)
        if policy and policy.paused:
            return False
    bot = await find_bot_by_id(db=context.db, bot_id=bot_id)
    return bot is not None and await access.allows(bot=bot, user_id=user_id, level=BotAccessLevel.EDIT)


def redacted(value: str) -> str:
    if re.search(
        r"(?i)bearer |password|authorization|private.key|api.key|secret|token|cookie|https?://[^ ]+\?", value
    ):
        return "[redacted]"
    return value[:500]


def _recovered(incident: Incident, observed: RunEvidence, case: Scenario | None) -> bool:
    failed = incident.evidence
    if (
        not failed
        or not observed.complete
        or observed.matched is not True
        or len(observed.receipts) != len(observed.outputs)
    ):
        return False
    blocked = [name for name, state in failed.steps.items() if state.startswith(StepBlocked.type)]
    if any(not observed.steps.get(name, "").startswith(StepCompleted.type) for name in blocked):
        return False
    if case:
        return _matches_fields(incident=incident, observed=failed, case=case)
    return bool(blocked and observed.receipts) and failed.fields == observed.fields


def _fields(origin: Event) -> dict[str, str | bool | int | None]:
    fields = triggers.values(event=origin)
    if isinstance(origin, ScheduleTriggered):
        fields.update(
            {
                "cron": origin.cron,
                "at": origin.at.isoformat(),
                "timezone": origin.timezone,
                "manual": origin.manual,
            }
        )
    return fields


async def evidence(
    context: HookContext, origin: Event | None, subscription: Subscription, graph: WorkflowGraph | None
) -> RunEvidence:
    if not origin:
        return RunEvidence(trigger=subscription.event_type)
    fields = _fields(origin=origin)
    steps: dict[str, str] = {}
    outputs: list[str] = []
    receipts: list[str] = []
    for node in graph.steps if graph else ():
        step = WorkflowStepRun(workflow_id=subscription.id, run_id=origin.id, step_id=node.id)
        for kind in (StepBlocked, StepSkipped, StepCompleted):
            marker = await context.store.find_event(db=context.db, key=step.key(event_type=kind.type))
            if not marker:
                continue
            state = kind.type
            if isinstance(marker, StepCompleted):
                source = await context.store.get_event(db=context.db, event_id=marker.result_id)
                text = (
                    marker.result.text
                    if marker.result
                    else source.text
                    if isinstance(source, BotTurnCompleted)
                    else ""
                )
                if isinstance(node, OutputStep):
                    if node.delivery == "notification":
                        source = await context.store.find_event(
                            db=context.db, key=step.key(event_type=NotificationDelivered.type)
                        )
                    if source and not isinstance(source, ActionRequested):
                        receipts.append(f"{node.id} {source.type} {source.id}")
                    outputs.append(redacted(value=text))
                if text:
                    state += " " + redacted(value=text)
            elif isinstance(marker, StepBlocked) and marker.causation_id:
                cause = await context.store.get_event(db=context.db, event_id=marker.causation_id)
                if isinstance(cause, BotTurnCompleted):
                    state += " " + redacted(value=cause.text)
                if isinstance(cause, BotTurnFailed):
                    state += " " + redacted(value=cause.reason)
            steps[node.id] = state
            break
    return RunEvidence(
        trigger=origin.type,
        complete=all(
            redacted(value=key) == key and (not isinstance(value, str) or redacted(value=value) == value)
            for key, value in fields.items()
        ),
        matched=triggers.matches(event=origin, subscription=subscription)
        if not isinstance(origin, ScheduleTriggered)
        else True,
        fields={
            key: redacted(value=value) if isinstance(value, str) else value
            for key, value in fields.items()
            if redacted(value=key) == key
        },
        steps=steps,
        outputs=tuple(outputs),
        receipts=tuple(receipts),
    )


@dataclass(frozen=True)
class InspectedRun:
    subscription: Subscription
    user_id: UUID
    title: str
    graph: WorkflowGraph | None
    revision: WorkflowRevision | None
    origin: Event | None
    at: datetime | None
    run_id: UUID | None

    @property
    def occurrence(self) -> str:
        return self.at.isoformat() if self.at else str(self.run_id)

    @property
    def family_id(self) -> UUID:
        return self.revision.family_id if self.revision else self.subscription.id


async def inspect_run(
    *,
    cooldown: timedelta,
    context: HookContext,
    access: BotAccessProtocol,
    workflow_id: UUID,
    run_id: UUID | None = None,
    at: datetime | None = None,
    failure: str | None = None,
    behavioural: bool = False,
) -> None:
    run = await _find_run(context=context, workflow_id=workflow_id, run_id=run_id, at=at)
    if run is None:
        return

    if failure is None:
        failure = await _problem(context=context, graph=run.graph, workflow_id=workflow_id, origin=run.origin)
    if not await allowed(
        context=context, access=access, bot_id=run.subscription.bot_id, user_id=run.user_id, graph=run.graph
    ):
        return
    if not await find_subscription_for_update(db=context.db, subscription_id=workflow_id):
        return

    await _assess(cooldown=cooldown, context=context, run=run, failure=failure, behavioural=behavioural)


async def _find_run(
    context: HookContext, workflow_id: UUID, run_id: UUID | None, at: datetime | None
) -> InspectedRun | None:
    subscription = await find_subscription(db=context.db, subscription_id=workflow_id)
    if (
        not subscription
        or not subscription.created_by_user_id
        or (subscription.expires_at and subscription.expires_at <= utc_now())
    ):
        return None

    origin = None
    if at is not None:
        origin = await context.store.find_event(
            db=context.db, key=trigger_key(subscription_id=workflow_id, at=at)
        )
    elif run_id is not None:
        origin = await context.store.get_event(db=context.db, event_id=run_id)

    if isinstance(origin, ScheduleTriggered) and not origin.manual:
        at = origin.at.astimezone(UTC)
    if origin is None and at is None:
        return None
    if subscription.event_type != (origin.type if origin else ScheduleTriggered.type):
        return None

    definition = await find_definition(db=context.db, subscription_id=workflow_id)
    return InspectedRun(
        subscription=subscription,
        user_id=subscription.created_by_user_id,
        title=definition.title if definition else "Scheduled turn",
        graph=definition.graph if definition else None,
        revision=await find_revision(db=context.db, workflow_id=workflow_id),
        origin=origin,
        at=at,
        run_id=run_id,
    )


async def _assess(
    *, cooldown: timedelta, context: HookContext, run: InspectedRun, failure: str | None, behavioural: bool
) -> None:
    pointer = await queries.find_recovery(db=context.db, workflow_id=run.subscription.id)
    last = await context.store.get_event(db=context.db, event_id=pointer) if pointer else None
    reviewed = last if isinstance(last, REVIEWABLE) else None
    comparison = None
    observed = None

    if failure is not None or reviewed is not None:
        observed = await evidence(
            context=context, origin=run.origin, subscription=run.subscription, graph=run.graph
        )

    if failure is None and observed is not None and reviewed is not None:
        behavioural = True
        result = await _completed(
            context=context, origin=run.origin, last=reviewed, observed=observed, graph=run.graph
        )
        if isinstance(result, EffectComparison):
            comparison = result
        else:
            failure = result

    if failure is not None:
        await _report_failure(
            context=context,
            run=run,
            failure=failure,
            behavioural=behavioural,
            observed=observed,
            correlation_id=_open_repair(last=last, cooldown=cooldown) or uuid7(),
        )
    elif run.origin is not None:
        await _report_inspected(
            context=context,
            run=run,
            origin=run.origin,
            comparison=comparison,
            priority=_audit_priority(run=run, origin=run.origin, last=reviewed, observed=observed),
        )


def _open_repair(last: Event | None, cooldown: timedelta) -> UUID | None:
    if isinstance(last, (RepairApplied, RepairDeferred)) and utc_now() - last.occurred_at < cooldown:
        return last.chain_id

    return None


def _audit_priority(
    run: InspectedRun, origin: Event, last: RecoveryEvent | None, observed: RunEvidence | None
) -> int:
    if (
        observed is None
        or last is None
        or run.graph is None
        or not run.graph.decisions
        or isinstance(origin, ScheduleTriggered)
        or origin.occurred_at <= last.occurred_at
        or _matching_case(origin=origin, incident=last.incident, observed=observed, graph=run.graph)
    ):
        return 0

    recent = isinstance(
        last, (RepairApplied, RepairVerified)
    ) and origin.occurred_at - last.occurred_at < timedelta(days=1)

    return 1 + int(not observed.outputs) + int(recent)


async def _report_inspected(
    context: HookContext,
    run: InspectedRun,
    origin: Event,
    comparison: EffectComparison | None,
    priority: int,
) -> None:
    await context.events.emit(
        event=RunInspected(
            key=f"{RunInspected.type}:{run.subscription.id}:{run.occurrence}",
            workflow_id=run.subscription.id,
            family_id=run.family_id,
            bot_id=run.subscription.bot_id,
            user_id=run.user_id,
            title=run.title,
            revision_id=run.revision.id if run.revision else None,
            run_id=origin.id,
            occurrence=run.occurrence,
            priority=priority,
            comparison=comparison,
        )
    )


async def _report_failure(
    *,
    context: HookContext,
    run: InspectedRun,
    failure: str,
    behavioural: bool,
    observed: RunEvidence | None,
    correlation_id: UUID,
) -> None:
    revision = run.revision
    base = Automation.from_plan(plan=WorkflowCreate.model_validate_json(revision.plan)) if revision else None
    await context.events.emit(
        event=FailureDetected(
            key=f"workflows.failure:{run.subscription.id}:{run.occurrence}",
            correlation_id=correlation_id,
            incident=Incident(
                workflow_id=run.subscription.id,
                user_id=run.user_id,
                bot_id=run.subscription.bot_id,
                occurrence=run.occurrence,
                title=run.title,
                failure=failure,
                run_at=run.at or (run.origin.occurred_at if run.origin else None),
                behavioural=behavioural,
                original=run.graph,
                candidate=run.graph,
                intent="\n".join(revision.requests) if revision else "",
                revision_id=revision.id if revision else None,
                family_id=run.family_id,
                base=base,
                plan=base,
                evidence=observed,
            ),
        )
    )


def _matching_case(
    *, origin: Event, incident: Incident, observed: RunEvidence, graph: WorkflowGraph
) -> Scenario | None:
    expected = incident.expectations
    if not expected:
        return None
    cases = incident.regressions + expected.cases + (incident.holdout.cases if incident.holdout else ())
    if isinstance(origin, ScheduleTriggered):
        if origin.manual or any(case.observation is not None for case in cases):
            return None
        timing = ScheduleTiming(cron=expected.cron, run_at=expected.run_at, timezone=expected.timezone)
        if timing.next_after(after=origin.at - timedelta(seconds=1)) != origin.at:
            return None
        return cases[0] if len({case.outputs for case in cases}) == 1 else None

    for case in cases:
        if case.observation is not None or (not case.fields and not graph.direct):
            continue
        if _matches_fields(incident=incident, observed=observed, case=case):
            return case
    return None


def _matches_fields(incident: Incident, observed: RunEvidence, case: Scenario) -> bool:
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


async def _completed(
    *,
    context: HookContext,
    origin: Event | None,
    last: RecoveryEvent,
    observed: RunEvidence,
    graph: WorkflowGraph | None,
) -> str | EffectComparison | None:
    if not origin or origin.occurred_at <= last.occurred_at:
        return None
    case = (
        _matching_case(origin=origin, incident=last.incident, observed=observed, graph=graph)
        if graph
        else None
    )
    if case:
        comparison = verification.compare(case=case, actual=observed.outputs)
        if comparison is False:
            return "Actual delivery differed from a frozen source case."
        if isinstance(comparison, EffectComparison) and not any(
            prior.case == case and prior.actual == observed.outputs for prior in last.incident.accepted
        ):
            return comparison
    await confirm(context=context, last=last, case=case, observed=observed, run_id=origin.id)
    return None


async def confirm(
    context: HookContext, last: RecoveryEvent, case: Scenario | None, observed: RunEvidence, run_id: UUID
) -> None:
    relevant = (
        case is not None
        and bool(case.outputs)
        and observed.complete
        and observed.matched is True
        and len(observed.receipts) == len(observed.outputs)
        and (not last.incident.regressions or case == last.incident.regressions[0])
    )
    follow: RecoveryEvent
    if isinstance(last, RepairApplied) and relevant and last.incident.baseline_failure is not None:
        follow = RepairVerified(
            incident=last.incident, correlation_id=last.chain_id, run_id=run_id, confirmation=observed
        )
    elif isinstance(last, (MaintenanceChecked, WorkflowActivated)) or (
        isinstance(last, VerificationInconclusive)
        and _recovered(incident=last.incident, observed=observed, case=case)
    ):
        follow = RunHealthy(incident=last.incident, correlation_id=last.chain_id, run_id=run_id)
    else:
        return
    await queries.update_recovery(db=context.db, workflow_id=last.incident.workflow_id, event_id=follow.id)
    await context.events.emit(event=follow)
    return


async def failed_turn(
    cooldown: timedelta, context: HookContext, access: BotAccessProtocol, event: BotTurnFailed
) -> None:
    source = await context.store.get_event(db=context.db, event_id=event.origin_event_id)
    if isinstance(source, StepReady):
        await inspect_run(
            cooldown=cooldown,
            context=context,
            access=access,
            workflow_id=source.workflow_id,
            run_id=source.run_id,
            failure=f"Agent step {source.step_id} failed. {redacted(value=event.reason)}",
        )
    elif isinstance(source, ScheduleTriggered):
        await inspect_run(
            cooldown=cooldown,
            context=context,
            access=access,
            workflow_id=source.subscription_id,
            run_id=source.id,
            failure=f"The scheduled turn failed. {redacted(value=event.reason)}",
        )
    elif source and event.causation_id:
        request = await context.store.get_event(db=context.db, event_id=event.causation_id)
        if isinstance(request, BotTurnRequested) and request.subscription_id:
            definition = await find_definition(db=context.db, subscription_id=request.subscription_id)
            if definition and definition.graph:
                await inspect_run(
                    cooldown=cooldown,
                    context=context,
                    access=access,
                    workflow_id=request.subscription_id,
                    run_id=source.id,
                    failure="The workflow turn failed.",
                )


async def failed_action(
    cooldown: timedelta, context: HookContext, access: BotAccessProtocol, source: Event | None
) -> None:
    if source and source.causation_id and not isinstance(source, ActionRequested):
        source = await context.store.get_event(db=context.db, event_id=source.causation_id)
    if isinstance(source, ActionRequested):
        await inspect_run(
            cooldown=cooldown,
            context=context,
            access=access,
            workflow_id=source.step.workflow_id,
            run_id=source.step.run_id,
            failure=f"Step {source.step.step_id} failed. Check for external effects before retrying.",
        )
