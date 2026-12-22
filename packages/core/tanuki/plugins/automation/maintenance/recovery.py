from collections.abc import Mapping
from datetime import timedelta
from decimal import Decimal
from uuid import UUID

from pydantic import ValidationError

from tanuki.errors.base import TanukiError
from tanuki.lib.clock import utc_now
from tanuki.lib.dependencies import AccessDep, SubscriptionDep
from tanuki.lib.engine.hooks import HookContext, Hooks, hook
from tanuki.plugins.automation.maintenance import (
    acceptance,
    contracts,
    outages,
    queries,
    verification,
    watchdog,
)
from tanuki.plugins.automation.maintenance.events import (
    REVIEW_ORIGINS,
    ApprovalRequired,
    AuditRequested,
    ExpectationsRequested,
    FailureDetected,
    Incident,
    MaintenanceChecked,
    OutageCheckRequested,
    ProbeRequested,
    RecoveryEvent,
    RepairApplied,
    RepairApproved,
    RepairDeferred,
    RepairExhausted,
    RepairProposal,
    RepairProposed,
    RepairRequested,
    RepairVerified,
    ReviewExpired,
    ReviewTurn,
    RunHealthy,
    RunInspected,
    ScenarioRequested,
    SimulationCompleted,
    VerificationInconclusive,
    VerificationRequested,
    WorkflowActivated,
)
from tanuki.plugins.automation.maintenance.schema import (
    MAX_SCENARIO_FIELDS,
    AcceptanceCases,
    EffectComparison,
    EffectVerdict,
    ExpectedEffect,
)
from tanuki.plugins.automation.schedules.events import ScheduleTriggered
from tanuki.plugins.automation.workflows.dependencies import WorkflowDep
from tanuki.plugins.automation.workflows.errors import InvalidWorkflowError
from tanuki.plugins.automation.workflows.events import NotificationDelivered
from tanuki.plugins.automation.workflows.queries import (
    find_definition,
    find_revision,
    find_subscription_for_update,
)
from tanuki.plugins.automation.workflows.schema import Automation, SimulationCreate
from tanuki.plugins.automation.workflows.service import WorkflowService
from tanuki.plugins.automation.workflows.simulation import simulate
from tanuki.proto import BotAccessProtocol, SubscriptionManageProtocol
from tanuki.queries.bot import find_bot_by_id
from tanuki.queries.user import find_user
from tanuki.schema.events.bot import (
    BotTurnCompleted,
    BotTurnEvent,
    BotTurnFailed,
    BotTurnSkipped,
    TurnDelivery,
    turn_partition,
)
from tanuki.schema.subscription import (
    SubscriptionCondition,
    SubscriptionCreate,
    SubscriptionFilter,
    SubscriptionOperator,
    SubscriptionOrigin,
)
from tanuki.schema.workflow import RUN_GRACE


async def current(context: HookContext, workflow_id: UUID) -> RecoveryEvent | None:
    pointer = await queries.find_recovery(db=context.db, workflow_id=workflow_id)
    if pointer:
        event = await context.store.get_event(db=context.db, event_id=pointer)
        if isinstance(event, RecoveryEvent):
            return event
    return None


async def eligible(context: HookContext, access: BotAccessProtocol, incident: Incident) -> bool:
    identifier = incident.workflow_id
    if not incident.draft:
        subscription = await find_subscription_for_update(db=context.db, subscription_id=identifier)
        if (
            not subscription
            or subscription.origin == SubscriptionOrigin.SYSTEM
            or subscription.bot_id != incident.bot_id
            or subscription.created_by_user_id != incident.user_id
            or (subscription.expires_at and subscription.expires_at <= utc_now())
        ):
            return False
    definition = await find_definition(db=context.db, subscription_id=identifier, lock=True)
    if (definition.graph if definition else None) != incident.original:
        return False
    revision = await find_revision(db=context.db, workflow_id=identifier)
    if (
        not revision
        or revision.id != incident.revision_id
        or not revision.delegated
        or revision.user_id != incident.user_id
        or revision.bot_id != incident.bot_id
    ):
        return False
    if incident.draft:
        user = await find_user(db=context.db, user_id=incident.user_id)
        if (
            not user
            or not definition
            or not definition.draft
            or definition.draft.origin == SubscriptionOrigin.SYSTEM
            or definition.draft.created_by != user.actor_id
        ):
            return False
    return await watchdog.allowed(
        context=context,
        access=access,
        bot_id=incident.bot_id,
        user_id=incident.user_id,
        graph=incident.original,
    )


async def active(context: HookContext, access: BotAccessProtocol, event: RecoveryEvent) -> bool:
    if not await eligible(context=context, access=access, incident=event.incident):
        return False
    return await queries.find_recovery(db=context.db, workflow_id=event.incident.workflow_id) == event.id


async def transition(context: HookContext, event: RecoveryEvent) -> None:
    await queries.update_recovery(db=context.db, workflow_id=event.incident.workflow_id, event_id=event.id)
    await context.events.emit(event=event)


async def turn(context: HookContext, subscriptions: SubscriptionManageProtocol, event: ReviewTurn) -> None:
    item = event.incident
    bot = await find_bot_by_id(db=context.db, bot_id=item.bot_id)
    if not bot:
        return
    await subscriptions.ensure_subscription(
        bot=bot,
        draft=SubscriptionCreate(
            event_type=event.type,
            filter=SubscriptionFilter(
                conditions=[
                    SubscriptionCondition(
                        field="route", operator=SubscriptionOperator.EQUALS, value=event.route
                    )
                ]
            ),
            delivery=TurnDelivery.NONE,
        ),
        created_by="workflows",
        created_by_user_id=item.user_id,
        origin=SubscriptionOrigin.SYSTEM,
    )
    if isinstance(event, AuditRequested):
        await context.events.emit(event=event)
        return
    await transition(context=context, event=event)
    await context.events.emit(
        event=ReviewExpired(workflow_id=item.workflow_id, review_id=event.id), delay=RUN_GRACE
    )


def proposed_plan(plan: Automation, proposal: RepairProposal) -> Automation | None:
    if sum(value is not None for value in (proposal.plan, proposal.patch, proposal.instruction)) != 1:
        return None
    candidate = proposal.plan
    if proposal.patch:
        try:
            candidate = proposal.patch.apply(plan=plan)
        except ValueError:
            return None
    if candidate is None and proposal.instruction is not None:
        if not plan.graph:
            candidate = plan.model_copy(update={"instruction": proposal.instruction})
        else:
            target = next((step for step in plan.graph.agents if step.id == proposal.step_id), None)
            if not target:
                return None
            replacement = target.model_copy(update={"instruction": proposal.instruction})
            steps = tuple(replacement if step == target else step for step in plan.graph.steps)
            candidate = plan.model_copy(update={"graph": plan.graph.model_copy(update={"steps": steps})})
    return candidate


def revised(incident: Incident, proposal: RepairProposal | None) -> Incident | None:
    plan = incident.plan
    base = incident.base
    if not plan or not base or not proposal or proposal.await_next_run:
        return None
    candidate = proposed_plan(plan=plan, proposal=proposal)
    if not candidate or candidate in (plan, base) or (candidate.graph and candidate.instruction is not None):
        return None
    if (
        base.graph
        and base.graph.decisions
        and (
            not candidate.graph
            or any(
                not any(step.examples == old.examples for step in candidate.graph.decisions)
                for old in base.graph.decisions
            )
        )
    ):
        return None
    try:
        reason = verification.approval(base=base, plan=candidate)
    except ValueError:
        return None
    return incident.model_copy(
        update={
            "plan": candidate,
            "candidate": candidate.graph,
            "approval": reason,
            "observed": (),
            "accepted": (),
        }
    )


async def can_defer(context: HookContext, item: Incident) -> bool:
    subscription = await find_subscription_for_update(db=context.db, subscription_id=item.workflow_id)
    return bool(
        subscription
        and subscription.event_type == ScheduleTriggered.type
        and any(condition.field == "cron" for condition in subscription.filter.conditions)
    )


async def notify(context: HookContext, item: Incident, reason: str, failure_id: UUID | None = None) -> None:
    summary = "Activation paused." if item.draft else item.failure
    await context.events.emit(
        event=NotificationDelivered(
            causation_id=failure_id,
            key=f"workflows.watchdog:{item.workflow_id}:{item.occurrence}",
            user_id=item.user_id,
            watchdog=True,
            bot_id=item.bot_id,
            workflow_id=item.workflow_id,
            title=f"Workflow needs attention · {item.title}",
            text=f"{summary} {reason} Workflow {item.workflow_id} · {item.occurrence}",
        )
    )


class RecoveryHooks(Hooks):
    verifier_models: Mapping[str, str]
    verifier_fallbacks: Mapping[str, str]
    repair_attempts: int
    repair_budget: Decimal
    repair_cooldown: timedelta

    async def _push(
        self, context: HookContext, subscriptions: SubscriptionManageProtocol, item: Incident, error: str
    ) -> None:
        item = item.model_copy(update={"history": (*item.history, error[:1500])})
        if item.attempt >= self.repair_attempts or item.cost >= self.repair_budget:
            await transition(context=context, event=RepairExhausted(incident=item))
            return
        item = item.model_copy(update={"attempt": item.attempt + 1, "observed": ()})
        await turn(context=context, subscriptions=subscriptions, event=RepairRequested(incident=item))

    @hook(OutageCheckRequested, name="check_outage")
    async def check_outage(
        self, event: OutageCheckRequested, context: HookContext, access: AccessDep
    ) -> None:
        subscription = await find_subscription_for_update(db=context.db, subscription_id=event.workflow_id)
        revision = await find_revision(db=context.db, workflow_id=event.workflow_id)
        if not subscription or (revision.id if revision else None) != event.revision_id:
            return
        prior = await outages.latest(context=context, identifier=event.revision_id or event.workflow_id)
        if not prior or prior.first_failure != event.first_failure or prior.notified or not prior.failed_runs:
            return
        item = prior.incident
        if (
            subscription.created_by_user_id != item.user_id
            or subscription.bot_id != item.bot_id
            or not await watchdog.allowed(
                context=context, access=access, bot_id=item.bot_id, user_id=item.user_id, graph=item.original
            )
        ):
            return
        await outages.escalate(context=context, prior=prior)
        await notify(
            context=context,
            item=item,
            reason=outages.message(item=item, reason="No recovery was confirmed within 24 hours."),
            failure_id=event.first_failure,
        )

    @hook(RunInspected, name="resolve_outage", partition=lambda event: f"availability:{event.workflow_id}")
    async def resolve_outage(self, event: RunInspected, context: HookContext) -> None:
        await outages.resolve(context=context, event=event)

    @hook(
        FailureDetected,
        name="begin_repair",
        partition=lambda event: f"availability:{event.incident.workflow_id}",
    )
    async def begin_repair(
        self,
        event: FailureDetected,
        context: HookContext,
        access: AccessDep,
        subscriptions: SubscriptionDep,
    ) -> None:
        item = event.incident
        if not item.behavioural or not await eligible(context=context, access=access, incident=item):
            subscription = await find_subscription_for_update(db=context.db, subscription_id=item.workflow_id)
            revision = await find_revision(db=context.db, workflow_id=item.workflow_id)
            if (
                subscription
                and subscription.created_by_user_id == item.user_id
                and subscription.bot_id == item.bot_id
                and (revision.id if revision else None) == item.revision_id
                and await watchdog.allowed(
                    context=context,
                    access=access,
                    bot_id=item.bot_id,
                    user_id=item.user_id,
                    graph=item.original,
                )
            ):
                reason = await outages.record(context=context, event=event, subscription=subscription)
                if reason is not None:
                    await notify(context=context, item=item, reason=reason)
            return
        previous = await current(context=context, workflow_id=item.workflow_id)
        if isinstance(previous, ApprovalRequired):
            return
        if previous and previous.incident.revision_id == item.revision_id:
            if isinstance(previous, VerificationInconclusive) and not previous.incident.initial:
                return
            elapsed = utc_now() - previous.occurred_at
            if isinstance(previous, (RepairApplied, RepairDeferred)):
                if elapsed < self.repair_cooldown:
                    item = item.model_copy(
                        update={
                            "attempt": previous.incident.attempt,
                            "history": previous.incident.history,
                            "cost": previous.incident.cost,
                        }
                    )
            elif isinstance(previous, RepairExhausted):
                if elapsed < self.repair_cooldown:
                    return
            elif (
                not isinstance(
                    previous,
                    (
                        RepairVerified,
                        MaintenanceChecked,
                        WorkflowActivated,
                        RunHealthy,
                        VerificationInconclusive,
                    ),
                )
                and elapsed < RUN_GRACE
            ):
                return
            item = item.model_copy(
                update={
                    "expectations": previous.incident.expectations,
                    "holdout": previous.incident.holdout,
                    "regressions": item.regressions + previous.incident.regressions,
                }
            )
        await self._occurrence(context=context, subscriptions=subscriptions, item=item)

    async def _occurrence(
        self, context: HookContext, subscriptions: SubscriptionManageProtocol, item: Incident
    ) -> None:
        evidence = item.evidence
        if (
            not evidence
            or evidence.matched is not True
            or not item.expectations
            or not item.holdout
            or evidence.trigger != item.expectations.event_type
            or not evidence.complete
            or len(evidence.fields) > MAX_SCENARIO_FIELDS
            or any(case.observation is not None for case in item.expectations.cases + item.holdout.cases)
        ):
            await transition(
                context=context,
                event=VerificationInconclusive(
                    incident=item, reason="The failed input could not be safely reproduced. Review the run."
                ),
            )
            return
        if item.cost >= self.repair_budget or item.attempt >= self.repair_attempts:
            await transition(context=context, event=RepairExhausted(incident=item))
            return
        known = [
            case
            for case in item.regressions + item.expectations.cases + item.holdout.cases
            if case.fields == evidence.fields or evidence.trigger == ScheduleTriggered.type
        ]
        if (
            len({len(case.outputs) for case in known}) > 1
            or len({case.outputs for case in known if case.exact}) > 1
        ):
            await transition(
                context=context,
                event=VerificationInconclusive(
                    incident=item, reason="Conflicting expectations for the failed input. Review the run."
                ),
            )
            return
        if known:
            case = next((case for case in known if case.exact), known[0])
            await self._baseline(
                context=context,
                subscriptions=subscriptions,
                item=item,
                effect=ExpectedEffect(
                    outputs=case.outputs, exact=case.exact, decision_fields=case.decision_fields
                ),
            )
            return
        bot = await find_bot_by_id(db=context.db, bot_id=item.bot_id)
        if not bot:
            return
        primary = self.verifier_models.get(bot.model_id, bot.model_id)
        await turn(
            context=context,
            subscriptions=subscriptions,
            event=ExpectationsRequested(
                incident=item,
                occurrence_only=True,
                catalogue="",
                verifier_model_id=primary,
                fallback_model_id=self.verifier_fallbacks.get(primary),
            ),
        )

    async def _baseline(
        self,
        context: HookContext,
        subscriptions: SubscriptionManageProtocol,
        item: Incident,
        effect: ExpectedEffect,
    ) -> None:
        case = acceptance.regression(item=item, effect=effect)
        regressions = (case, *(prior for prior in item.regressions if prior != case))
        item = item.model_copy(update={"regressions": regressions})
        await self._cases(context=context, subscriptions=subscriptions, item=item)

    @hook(
        VerificationRequested,
        name="verify_draft",
        partition=lambda event: turn_partition(
            bot_id=event.incident.bot_id, conversation_key=event.authoring_conversation or str(event.id)
        ),
    )
    async def verify_draft(
        self,
        event: VerificationRequested,
        context: HookContext,
        subscriptions: SubscriptionDep,
        access: AccessDep,
        workflows: WorkflowDep,
    ) -> None:
        if await active(context=context, access=access, event=event):
            await self._verify(
                context=context, subscriptions=subscriptions, workflows=workflows, item=event.incident
            )

    async def _verify(
        self,
        context: HookContext,
        subscriptions: SubscriptionManageProtocol,
        workflows: WorkflowService,
        item: Incident,
    ) -> None:
        if item.cost >= self.repair_budget:
            await transition(context=context, event=RepairExhausted(incident=item))
            return
        if item.expectations and item.holdout:
            await self._simulate(context=context, subscriptions=subscriptions, item=item)
            return
        bot = await find_bot_by_id(db=context.db, bot_id=item.bot_id)
        user = await find_user(db=context.db, user_id=item.user_id)
        if not bot or not user:
            return
        options = await workflows.authoring(bot=bot, user=user)
        catalogue, tool_names = contracts.catalogue(
            registry=self.tanuki.plugin_registry, options=options, intent=item.intent
        )
        primary = self.verifier_models.get(bot.model_id, bot.model_id)
        await turn(
            context=context,
            subscriptions=subscriptions,
            event=ExpectationsRequested(
                incident=item,
                catalogue=catalogue,
                event_fields={trigger.event_type: trigger.fields for trigger in options.triggers},
                tool_names=tool_names,
                verifier_model_id=primary,
                fallback_model_id=self.verifier_fallbacks.get(primary),
            ),
        )

    async def _check_case(
        self,
        context: HookContext,
        subscriptions: SubscriptionManageProtocol,
        item: Incident,
        request: ScenarioRequested | EffectComparison,
    ) -> None:
        if item.cost >= self.repair_budget:
            await transition(context=context, event=RepairExhausted(incident=item))
            return
        if isinstance(request, ScenarioRequested):
            await turn(context=context, subscriptions=subscriptions, event=request)
            return
        bot = await find_bot_by_id(db=context.db, bot_id=item.bot_id)
        if not bot:
            return
        primary = self.verifier_models.get(bot.model_id, bot.model_id)
        await turn(
            context=context,
            subscriptions=subscriptions,
            event=ExpectationsRequested(
                incident=item,
                comparison=request,
                catalogue="",
                verifier_model_id=primary,
                fallback_model_id=self.verifier_fallbacks.get(primary),
            ),
        )

    async def _cases(
        self, context: HookContext, subscriptions: SubscriptionManageProtocol, item: Incident, index: int = 0
    ) -> None:
        plan = item.plan
        if not plan or not item.expectations:
            await transition(context=context, event=VerificationInconclusive(incident=item))
            return
        try:
            error = verification.timing(plan=plan, expected=item.expectations)
        except ValueError:
            error = "Invalid timer specification."
        if (
            not error
            and item.baseline_failure is not None
            and plan != item.base
            and item.expectations.condition
            and item.expectations.condition not in plan.filter.conditions
        ):
            error = "Apply the comparison in filter.conditions. Preserve the decision examples."
        if not error:
            cases = item.regressions[:1]
            if item.initial or item.plan != item.base:
                cases = item.regressions + item.expectations.cases
            visible = len(cases)
            if item.holdout and (item.initial or item.plan != item.base):
                cases += item.holdout.cases
            for number, case in enumerate(cases[index:], start=index):
                result = verification.scenario(item=item, plan=plan, case=case, index=number)
                if not isinstance(result, str):
                    await self._check_case(
                        context=context, subscriptions=subscriptions, item=item, request=result
                    )
                    return
                item = item.model_copy(update={"observed": ()})
                if result:
                    error = (
                        result
                        if number < visible
                        else (
                            "An independent check failed. Reconsider the requested behaviour and boundaries."
                        )
                    )
                    break
        await transition(context=context, event=SimulationCompleted(incident=item, error=error or None))

    async def _simulate(
        self, context: HookContext, subscriptions: SubscriptionManageProtocol, item: Incident, index: int = 0
    ) -> None:
        graph = item.candidate
        if graph:
            preview = simulate(request=SimulationCreate(graph=graph))
            if preview.errors:
                await transition(
                    context=context, event=SimulationCompleted(incident=item, error=" ".join(preview.errors))
                )
                return
            if index < sum(len(step.examples) for step in graph.decisions):
                if item.cost >= self.repair_budget:
                    await transition(context=context, event=RepairExhausted(incident=item))
                    return
                await turn(
                    context=context,
                    subscriptions=subscriptions,
                    event=ProbeRequested(incident=item, index=index),
                )
                return
        if item.baseline_failure is not None and item.plan != item.base:
            simplified = acceptance.simplify(item=item)
            if simplified != item and simplified.candidate:
                preview = simulate(request=SimulationCreate(graph=simplified.candidate))
                if not preview.errors:
                    item = simplified
        await self._cases(context=context, subscriptions=subscriptions, item=item)

    @hook(
        BotTurnEvent,
        name="review_result",
        when=lambda event: (
            isinstance(event, (BotTurnCompleted, BotTurnFailed, BotTurnSkipped))
            and event.conversation_key.startswith("review:")
            and event.origin_plugin in REVIEW_ORIGINS
        ),
    )
    async def review_result(
        self,
        event: BotTurnCompleted | BotTurnFailed | BotTurnSkipped,
        context: HookContext,
        subscriptions: SubscriptionDep,
        access: AccessDep,
    ) -> None:
        source = await context.store.get_event(db=context.db, event_id=event.origin_event_id)
        if not isinstance(source, ReviewTurn) or not await active(
            context=context, access=access, event=source
        ):
            return
        item = source.incident
        text = event.text if isinstance(event, BotTurnCompleted) else ""
        if (
            isinstance(event, (BotTurnCompleted, BotTurnFailed))
            and event.usage
            and event.usage.cost_usd is not None
        ):
            item = item.model_copy(update={"cost": item.cost + event.usage.cost_usd})
        if isinstance(source, ExpectationsRequested):
            await self._expectations(
                context=context, subscriptions=subscriptions, item=item, source=source, text=text
            )
            return
        if isinstance(source, ScenarioRequested):
            if not isinstance(event, BotTurnCompleted):
                await transition(
                    context=context,
                    event=VerificationInconclusive(
                        incident=item.model_copy(update={"history": (*item.history, event.reason)})
                    ),
                )
                return
            item = item.model_copy(update={"observed": (*item.observed, text[:4000])})
            await self._cases(context=context, subscriptions=subscriptions, item=item, index=source.index)
            return
        if isinstance(source, RepairRequested):
            try:
                proposal = RepairProposal.model_validate_json(
                    text.strip().removeprefix("```json").removesuffix("```").strip()
                )
            except ValidationError as error:
                feedback = " ".join(
                    f"{entry['loc']}: {entry['msg']}"
                    for entry in error.errors(include_input=False, include_url=False)
                )
                item = item.model_copy(update={"history": (*item.history, feedback[:1200])})
                proposal = None
            await transition(context=context, event=RepairProposed(incident=item, proposal=proposal))
        elif isinstance(source, ProbeRequested) and item.candidate:
            step, case = [(step, case) for step in item.candidate.decisions for case in step.examples][
                source.index
            ]
            if not isinstance(event, BotTurnCompleted):
                reason = event.reason
                await transition(
                    context=context,
                    event=VerificationInconclusive(
                        incident=item.model_copy(
                            update={"history": (*item.history, f"Probe could not run: {reason}")}
                        )
                    ),
                )
                return
            if text != case.expected:
                error = (
                    f"Step {step.id}, example {source.index + 1} expected {case.expected!r}, "
                    f"got {text[:500]!r}."
                )
                await transition(context=context, event=SimulationCompleted(incident=item, error=error))
                return
            await self._simulate(
                context=context, subscriptions=subscriptions, item=item, index=source.index + 1
            )

    @hook(ReviewExpired, name="expire_review")
    async def expire_review(
        self, event: ReviewExpired, context: HookContext, access: AccessDep, subscriptions: SubscriptionDep
    ) -> None:
        source = await current(context=context, workflow_id=event.workflow_id)
        if (
            isinstance(source, ReviewTurn)
            and source.id == event.review_id
            and await active(context=context, access=access, event=source)
        ):
            if isinstance(source, ExpectationsRequested):
                await self._fallback(
                    context=context,
                    subscriptions=subscriptions,
                    source=source,
                    item=source.incident,
                    reason="Verifier timed out.",
                )
                return
            await self._push(
                context=context,
                subscriptions=subscriptions,
                item=source.incident,
                error="Review turn timed out.",
            )

    @hook(RepairProposed, name="test_proposal")
    async def test_proposal(
        self, event: RepairProposed, context: HookContext, access: AccessDep, subscriptions: SubscriptionDep
    ) -> None:
        if not await active(context=context, access=access, event=event):
            return
        proposal = event.proposal
        item = event.incident
        if proposal:
            item = item.model_copy(update={"history": (*item.history, proposal.reason[:600])})
        candidate = revised(incident=item, proposal=proposal)
        if candidate:
            await self._simulate(context=context, subscriptions=subscriptions, item=candidate)
        elif (
            proposal
            and proposal.await_next_run
            and not item.draft
            and proposal.instruction is None
            and await can_defer(context=context, item=item)
        ):
            await transition(
                context=context,
                event=RepairDeferred(incident=item.model_copy(update={"candidate": item.original})),
            )
        else:
            await self._push(
                context=context,
                subscriptions=subscriptions,
                item=item,
                error="Provide a revised plan preserving examples, or explain the blocker.",
            )

    @hook(SimulationCompleted, name="apply_verified")
    async def apply_verified(
        self,
        event: SimulationCompleted,
        context: HookContext,
        access: AccessDep,
        subscriptions: SubscriptionDep,
        workflows: WorkflowDep,
    ) -> None:
        if not await active(context=context, access=access, event=event):
            return
        item = event.incident
        if event.error is not None:
            if item.plan == item.base:
                item = item.model_copy(update={"baseline_failure": event.error})
            await self._push(context=context, subscriptions=subscriptions, item=item, error=event.error)
            return
        if not item.initial and item.plan == item.base:
            await transition(
                context=context,
                event=VerificationInconclusive(
                    incident=item,
                    reason="The failure did not recur in isolation. Review the live run.",
                ),
            )
            return
        if item.plan != item.base and item.baseline_failure is None:
            await transition(context=context, event=VerificationInconclusive(incident=item))
            return
        if (
            item.approval is None
            and not item.draft
            and item.plan != item.base
            and item.revision_id
            and not await queries.exists_verified_revision(db=context.db, revision_id=item.revision_id)
        ):
            item = item.model_copy(
                update={"approval": "Review the proposed correction to your unverified edit."}
            )
        if item.approval is not None:
            await transition(context=context, event=ApprovalRequired(incident=item))
            return
        await self._apply(context=context, item=item, workflows=workflows, subscriptions=subscriptions)

    @hook(RepairApproved, name="apply_approved")
    async def apply_approved(
        self,
        event: RepairApproved,
        context: HookContext,
        access: AccessDep,
        workflows: WorkflowDep,
        subscriptions: SubscriptionDep,
    ) -> None:
        if await active(context=context, access=access, event=event):
            await self._apply(
                context=context, item=event.incident, workflows=workflows, subscriptions=subscriptions
            )

    async def _apply(
        self,
        context: HookContext,
        item: Incident,
        workflows: WorkflowService,
        subscriptions: SubscriptionManageProtocol,
    ) -> None:
        bot = await find_bot_by_id(db=context.db, bot_id=item.bot_id)
        user = await find_user(db=context.db, user_id=item.user_id)
        if not bot or not user or not item.plan or not item.revision_id:
            return
        previous = item.workflow_id
        if not item.draft and item.plan == item.base:
            await transition(context=context, event=MaintenanceChecked(incident=item))
            return
        try:
            async with context.db.begin_nested():
                saved = await workflows.apply_revision(
                    bot=bot, user=user, workflow_id=previous, revision_id=item.revision_id, plan=item.plan
                )
        except TanukiError, ValueError:
            await self._push(
                context=context,
                subscriptions=subscriptions,
                item=item,
                error="Activation refused. Recheck access and configuration.",
            )
            return
        revision = await find_revision(db=context.db, workflow_id=saved.subscription.id)
        if not revision:
            raise InvalidWorkflowError(detail="Missing workflow revision.")
        item = item.model_copy(
            update={
                "draft": False,
                "workflow_id": saved.subscription.id,
                "original": item.candidate,
                "revision_id": revision.id,
            }
        )
        applied = (
            RepairApplied(incident=item)
            if item.baseline_failure is not None and item.plan != item.base
            else WorkflowActivated(incident=item)
        )
        if previous != item.workflow_id:
            await queries.update_recovery(db=context.db, workflow_id=previous, event_id=applied.id)
        await transition(context=context, event=applied)

    @hook(
        RecoveryEvent,
        name="notify_exhausted",
        when=lambda event: isinstance(event, (RepairExhausted, ApprovalRequired, VerificationInconclusive)),
    )
    async def notify_exhausted(
        self,
        event: RepairExhausted | ApprovalRequired | VerificationInconclusive,
        context: HookContext,
        access: AccessDep,
    ) -> None:
        item = event.incident
        if not await eligible(context=context, access=access, incident=item):
            return
        if isinstance(event, ApprovalRequired):
            if not await active(context=context, access=access, event=event):
                return
            reason = f"Review the proposed change in the workflow editor. {item.approval or ''}"
        elif isinstance(event, VerificationInconclusive):
            reason = event.reason
        else:
            limit = "budget" if item.cost >= self.repair_budget else "limit"
            unit = "attempt" if item.attempt == 1 else "attempts"
            reason = f"Repair {limit} reached after {item.attempt} {unit}."
        await notify(context=context, item=item, reason=reason)

    async def _fallback(
        self,
        context: HookContext,
        subscriptions: SubscriptionManageProtocol,
        source: ExpectationsRequested,
        item: Incident,
        reason: str,
    ) -> None:
        message = f"Verifier {source.verifier_model_id}: {reason}"
        item = item.model_copy(update={"history": (*item.history, message)})
        retry = source.feedback is None
        if (retry or source.fallback_model_id is not None) and item.cost < self.repair_budget:
            await turn(
                context=context,
                subscriptions=subscriptions,
                event=ExpectationsRequested(
                    incident=item,
                    catalogue=source.catalogue,
                    occurrence_only=source.occurrence_only,
                    comparison=source.comparison,
                    feedback=reason,
                    verifier_model_id=source.verifier_model_id if retry else source.fallback_model_id,
                    fallback_model_id=source.fallback_model_id if retry else None,
                    event_fields=source.event_fields,
                    tool_names=source.tool_names,
                ),
            )
            return
        await transition(context=context, event=VerificationInconclusive(incident=item))

    async def _grade(
        self,
        context: HookContext,
        subscriptions: SubscriptionManageProtocol,
        item: Incident,
        comparison: EffectComparison,
        text: str,
    ) -> None:
        verdict = EffectVerdict.model_validate_json(text)
        if verdict.matches is None:
            raise ValueError("Unable to establish whether the content satisfies the request.")
        if not verdict.matches:
            await transition(
                context=context,
                event=SimulationCompleted(
                    incident=item,
                    error="The delivered content failed the requested meaning or literal wording.",
                ),
            )
            return
        await self._cases(
            context=context,
            subscriptions=subscriptions,
            item=item.model_copy(update={"observed": (), "accepted": (*item.accepted, comparison)}),
            index=comparison.index + 1,
        )

    async def _expectations(
        self,
        context: HookContext,
        subscriptions: SubscriptionManageProtocol,
        item: Incident,
        source: ExpectationsRequested,
        text: str,
    ) -> None:
        try:
            if source.comparison:
                await self._grade(
                    context=context,
                    subscriptions=subscriptions,
                    item=item,
                    comparison=source.comparison,
                    text=text,
                )
                return
            if source.occurrence_only:
                effect = ExpectedEffect.model_validate_json(text)
                if effect.outputs is None:
                    await transition(
                        context=context,
                        event=VerificationInconclusive(
                            incident=item, reason="Clarify the expected result for the failed input."
                        ),
                    )
                else:
                    await self._baseline(
                        context=context, subscriptions=subscriptions, item=item, effect=effect
                    )
                return
            spec = AcceptanceCases.model_validate_json(text)
            if spec.rule == "unclear":
                await transition(
                    context=context,
                    event=VerificationInconclusive(
                        incident=item,
                        reason="Confirm the intended trigger, conditions and destination.",
                    ),
                )
                return
            contracts.validate(
                registry=self.tanuki.plugin_registry,
                spec=spec,
                event_fields=source.event_fields,
                tool_names=source.tool_names,
            )
            expected = acceptance.freeze(spec=spec)
            if item.expectations:
                acceptance.check_holdout(primary=item.expectations, holdout=expected)
        except ValueError as error:
            await self._fallback(
                context=context,
                subscriptions=subscriptions,
                item=item,
                source=source,
                reason="Invalid or missing structured output."
                if isinstance(error, ValidationError)
                else str(error)[:300],
            )
            return
        if not item.expectations:
            item = item.model_copy(update={"expectations": expected})
            if item.cost >= self.repair_budget:
                await transition(context=context, event=RepairExhausted(incident=item))
                return
            await turn(
                context=context,
                subscriptions=subscriptions,
                event=ExpectationsRequested(
                    incident=item,
                    catalogue=source.catalogue,
                    event_fields=source.event_fields,
                    tool_names=source.tool_names,
                    verifier_model_id=source.verifier_model_id,
                    fallback_model_id=source.fallback_model_id,
                ),
            )
            return
        item = item.model_copy(update={"holdout": expected})
        await self._simulate(context=context, subscriptions=subscriptions, item=item)
