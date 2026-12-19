import re
from datetime import UTC, datetime, timedelta
from uuid import UUID, uuid7

from tanuki.lib.clock import utc_now
from tanuki.lib.hooks import HookContext
from tanuki.models.subscription import Subscription
from tanuki.plugins.automation.schedules.events import ScheduleTriggered, trigger_key
from tanuki.plugins.automation.schedules.schema import ScheduleTiming
from tanuki.plugins.automation.workflows import queries, triggers, verification
from tanuki.plugins.automation.workflows.events import (
    ActionRequested,
    FailureDetected,
    Incident,
    MaintenanceChecked,
    NotificationDelivered,
    RecoveryEvent,
    RepairApplied,
    RepairDeferred,
    RepairExhausted,
    RepairVerified,
    RunHealthy,
    RunInspected,
    StepBlocked,
    StepCompleted,
    StepReady,
    StepSkipped,
    VerificationInconclusive,
    WorkflowActivated,
)
from tanuki.plugins.automation.workflows.schema import (
    Automation,
    EffectComparison,
    OutputStep,
    RunEvidence,
    Scenario,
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
    subscription = await find_subscription(db=context.db, subscription_id=workflow_id)
    if (
        not subscription
        or not subscription.created_by_user_id
        or (subscription.expires_at and subscription.expires_at <= utc_now())
    ):
        return

    if at is not None:
        origin = await context.store.find_event(
            db=context.db, key=trigger_key(subscription_id=workflow_id, at=at)
        )
    elif run_id is not None:
        origin = await context.store.get_event(db=context.db, event_id=run_id)
    else:
        return

    if isinstance(origin, ScheduleTriggered) and not origin.manual:
        at = origin.at.astimezone(UTC)
    elif origin is None and at is None:
        return

    if subscription.event_type != (origin.type if origin else ScheduleTriggered.type):
        return
    definition = await queries.find_definition(db=context.db, subscription_id=workflow_id)
    graph = definition.graph if definition else None
    if failure is None:
        failure = await _problem(context=context, graph=graph, workflow_id=workflow_id, origin=origin)
    user_id = subscription.created_by_user_id
    if not await allowed(
        context=context, access=access, bot_id=subscription.bot_id, user_id=user_id, graph=graph
    ):
        return

    if not await queries.find_subscription_for_update(db=context.db, subscription_id=workflow_id):
        return
    await _assess(
        cooldown=cooldown,
        context=context,
        subscription=subscription,
        user_id=user_id,
        graph=graph,
        origin=origin,
        at=at,
        run_id=run_id,
        failure=failure,
        behavioural=behavioural,
    )


async def _assess(
    *,
    cooldown: timedelta,
    context: HookContext,
    subscription: Subscription,
    user_id: UUID,
    graph: WorkflowGraph | None,
    origin: Event | None,
    at: datetime | None,
    run_id: UUID | None,
    failure: str | None,
    behavioural: bool,
) -> None:
    workflow_id = subscription.id
    definition = await queries.find_definition(db=context.db, subscription_id=workflow_id)
    revision = await queries.find_revision(db=context.db, workflow_id=workflow_id)
    previous_id = await queries.find_recovery(db=context.db, workflow_id=workflow_id)
    last = await context.store.get_event(db=context.db, event_id=previous_id) if previous_id else None
    reviewable = isinstance(
        last,
        (
            MaintenanceChecked,
            WorkflowActivated,
            RepairApplied,
            RepairDeferred,
            RepairExhausted,
            RunHealthy,
            RepairVerified,
            VerificationInconclusive,
        ),
    )
    comparison = None
    observed = None
    if failure is not None or reviewable:
        observed = await evidence(context=context, origin=origin, subscription=subscription, graph=graph)
    if failure is None and observed and isinstance(last, RecoveryEvent):
        behavioural = True
        result = await _completed(context=context, origin=origin, last=last, observed=observed, graph=graph)
        if isinstance(result, EffectComparison):
            comparison = result
        else:
            failure = result
    occurrence = at.isoformat() if at else str(run_id)
    label = definition.title if definition else "Scheduled turn"
    if failure is None:
        if origin:
            priority = 0
            if (
                observed
                and graph
                and graph.decisions
                and isinstance(last, RecoveryEvent)
                and not isinstance(origin, ScheduleTriggered)
                and origin.occurred_at > last.occurred_at
                and not _matching_case(origin=origin, incident=last.incident, observed=observed, graph=graph)
            ):
                recent = isinstance(
                    last, (RepairApplied, RepairVerified)
                ) and origin.occurred_at - last.occurred_at < timedelta(days=1)
                priority = 1 + int(not observed.outputs) + int(recent)
            await context.events.emit(
                event=RunInspected(
                    key=f"{RunInspected.type}:{workflow_id}:{occurrence}",
                    workflow_id=workflow_id,
                    family_id=revision.family_id if revision else workflow_id,
                    bot_id=subscription.bot_id,
                    user_id=user_id,
                    title=label,
                    revision_id=revision.id if revision else None,
                    run_id=origin.id,
                    occurrence=occurrence,
                    priority=priority,
                    comparison=comparison,
                )
            )
        return
    base = Automation.from_plan(plan=WorkflowCreate.model_validate_json(revision.plan)) if revision else None
    pending = isinstance(last, (RepairApplied, RepairDeferred)) and utc_now() - last.occurred_at < cooldown
    await context.events.emit(
        event=FailureDetected(
            key=f"workflows.failure:{workflow_id}:{occurrence}",
            correlation_id=last.chain_id if pending and last else uuid7(),
            incident=Incident(
                workflow_id=workflow_id,
                user_id=user_id,
                bot_id=subscription.bot_id,
                occurrence=occurrence,
                title=label,
                failure=failure,
                run_at=at or (origin.occurred_at if origin else None),
                behavioural=behavioural,
                original=graph,
                candidate=graph,
                intent="\n".join(revision.requests) if revision else "",
                revision_id=revision.id if revision else None,
                family_id=revision.family_id if revision else workflow_id,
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
            definition = await queries.find_definition(db=context.db, subscription_id=request.subscription_id)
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
