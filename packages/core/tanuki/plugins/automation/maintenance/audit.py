from collections.abc import Mapping
from datetime import timedelta
from decimal import Decimal
from hashlib import sha256
from uuid import UUID, uuid7

from tanuki.lib.clock import utc_now
from tanuki.lib.dependencies import AccessDep, SubscriptionDep
from tanuki.lib.engine.hooks import HookContext, Hooks, hook
from tanuki.plugins.automation.maintenance import acceptance, queries, verification, watchdog
from tanuki.plugins.automation.maintenance.events import (
    REVIEW_ORIGINS,
    AuditCompleted,
    AuditRequested,
    FailureDetected,
    Incident,
    MaintenanceChecked,
    RepairApplied,
    RepairVerified,
    RunHealthy,
    RunInspected,
    VerificationInconclusive,
    WorkflowActivated,
)
from tanuki.plugins.automation.maintenance.recovery import current, eligible, turn
from tanuki.plugins.automation.maintenance.schema import (
    MAX_SCENARIO_FIELDS,
    EffectComparison,
    EffectVerdict,
    ExpectedEffect,
    Scenario,
)
from tanuki.plugins.automation.workflows.queries import find_revision, find_subscription_for_update
from tanuki.plugins.automation.workflows.schema import Automation, WorkflowCreate
from tanuki.queries.bot import find_bot_by_id
from tanuki.schema.events.bot import BotTurnCompleted, BotTurnEvent, BotTurnFailed, BotTurnSkipped


def _verdict(
    source: AuditRequested, text: str, actual: tuple[str, ...]
) -> tuple[Scenario, bool | EffectComparison]:
    if source.comparison:
        verdict = EffectVerdict.model_validate_json(text)
        if verdict.matches is None:
            raise ValueError("Uncertain content match.")
        return source.comparison.case, verdict.matches
    effect = ExpectedEffect.model_validate_json(text)
    case = acceptance.regression(item=source.incident, effect=effect)
    return case, verification.compare(case=case, actual=actual)


class AuditHooks(Hooks):
    audit_rate: float
    audit_daily_limit: int
    audit_daily_budget: Decimal
    verifier_models: Mapping[str, str]

    async def _within_audit_budget(self, context: HookContext, bot_id: UUID) -> bool:
        costs = await queries.list_audit_costs(
            db=context.db, bot_id=bot_id, since=utc_now() - timedelta(days=1)
        )
        return (
            len(costs) < self.audit_daily_limit
            and None not in costs
            and sum(Decimal(cost) for cost in costs if cost is not None) < self.audit_daily_budget
        )

    @hook(
        RunInspected,
        name="sample_run",
        when=lambda event: event.priority > 0 or event.comparison is not None,
        partition=lambda event: f"workflow-audits:{event.bot_id}",
    )
    async def sample_run(
        self, event: RunInspected, context: HookContext, access: AccessDep, subscriptions: SubscriptionDep
    ) -> None:
        draw = int.from_bytes(sha256(event.dedupe_key.encode()).digest()[:8]) / 2**64
        if (
            not self.audit_rate
            or (event.comparison is None and draw >= self.audit_rate * event.priority)
            or not self.audit_daily_limit
            or not self.audit_daily_budget
        ):
            return
        if not await self._within_audit_budget(context=context, bot_id=event.bot_id):
            return

        subscription = await find_subscription_for_update(db=context.db, subscription_id=event.workflow_id)
        review = await current(context=context, workflow_id=event.workflow_id)
        if not subscription or not isinstance(
            review,
            (
                MaintenanceChecked,
                WorkflowActivated,
                RunHealthy,
                RepairApplied,
                RepairVerified,
                VerificationInconclusive,
            ),
        ):
            return
        prior = review.incident
        graph = prior.original
        if (
            (isinstance(review, VerificationInconclusive) and not prior.initial)
            or not graph
            or graph.code_steps
            or (event.comparison is None and graph.agents != graph.decisions)
            or prior.revision_id != event.revision_id
            or not prior.intent
            or not prior.plan
            or not prior.expectations
            or not prior.holdout
            or any(case.observation is not None for case in prior.expectations.cases + prior.holdout.cases)
            or not await eligible(context=context, access=access, incident=prior)
        ):
            return
        origin = await context.store.get_event(db=context.db, event_id=event.run_id)
        bot = await find_bot_by_id(db=context.db, bot_id=event.bot_id)
        revision = await find_revision(db=context.db, workflow_id=event.workflow_id)
        if not origin or not bot or not revision or revision.id != event.revision_id:
            return
        evidence = await watchdog.evidence(
            context=context, origin=origin, subscription=subscription, graph=graph
        )
        if (
            not evidence.complete
            or evidence.matched is not True
            or (not evidence.fields and event.comparison is None)
            or any(text == "[redacted]" for text in evidence.outputs)
            or len(evidence.fields) > MAX_SCENARIO_FIELDS
            or len(evidence.receipts) != len(evidence.outputs)
            or evidence.trigger != prior.expectations.event_type
        ):
            return
        base = Automation.from_plan(plan=WorkflowCreate.model_validate_json(revision.plan))
        item = Incident(
            workflow_id=event.workflow_id,
            revision_id=event.revision_id,
            family_id=event.family_id,
            user_id=event.user_id,
            bot_id=event.bot_id,
            title=event.title,
            occurrence=event.occurrence,
            failure="The observed result differed from the sampled expectation.",
            intent=prior.intent,
            original=graph,
            candidate=graph,
            base=base,
            plan=base,
            evidence=evidence,
            expectations=prior.expectations,
            holdout=prior.holdout,
            behavioural=True,
        )
        await turn(
            context=context,
            subscriptions=subscriptions,
            event=AuditRequested(
                incident=item,
                review_id=review.id,
                run_id=event.run_id,
                comparison=event.comparison,
                correlation_id=uuid7(),
                verifier_model_id=self.verifier_models.get(bot.model_id, bot.model_id),
                key=f"{AuditRequested.type}:{event.workflow_id}:{event.occurrence}",
            ),
        )

    @hook(
        BotTurnEvent,
        name="audit_result",
        partition=lambda event: f"workflow-audits:{event.bot_id}",
        when=lambda event: (
            isinstance(event, (BotTurnCompleted, BotTurnFailed, BotTurnSkipped))
            and event.origin_plugin in REVIEW_ORIGINS
            and event.conversation_key.startswith("audit:")
        ),
    )
    async def audit_result(
        self,
        event: BotTurnCompleted | BotTurnFailed | BotTurnSkipped,
        context: HookContext,
        access: AccessDep,
        subscriptions: SubscriptionDep,
    ) -> None:
        source = await context.store.get_event(db=context.db, event_id=event.origin_event_id)
        if not isinstance(source, AuditRequested) or event.bot_id != source.incident.bot_id:
            return
        item = source.incident
        usage = None if isinstance(event, BotTurnSkipped) else event.usage
        cost = usage.cost_usd if usage else None
        identifier = source.audit_id or source.id
        if source.audit_id:
            cost = cost + source.first_cost if cost is not None and source.first_cost is not None else None
        result = AuditCompleted(
            key=f"{AuditCompleted.type}:{identifier}",
            causation_id=identifier,
            outcome="inconclusive",
            cost=cost,
        )
        if not isinstance(event, BotTurnCompleted) or not item.evidence:
            await context.events.emit(event=result)
            return
        if (
            not await eligible(context=context, access=access, incident=item)
            or await queries.find_recovery(db=context.db, workflow_id=item.workflow_id) != source.review_id
        ):
            await context.events.emit(event=result.model_copy(update={"outcome": "stale"}))
            return

        try:
            case, verdict = _verdict(source=source, text=event.text, actual=item.evidence.outputs)
        except ValueError:
            await context.events.emit(event=result)
            return
        if isinstance(verdict, EffectComparison):
            if cost is None or not await self._within_audit_budget(context=context, bot_id=item.bot_id):
                await context.events.emit(event=result)
                return
            await turn(
                context=context,
                subscriptions=subscriptions,
                event=AuditRequested(
                    incident=item,
                    review_id=source.review_id,
                    run_id=source.run_id,
                    audit_id=source.id,
                    comparison=verdict,
                    first_cost=cost,
                    verifier_model_id=source.verifier_model_id,
                    key=f"{AuditRequested.type}:content:{source.id}",
                ),
            )
            return
        await context.events.emit(
            event=result.model_copy(update={"outcome": "matched" if verdict else "mismatch"})
        )
        if not verdict:
            await context.events.emit(
                event=FailureDetected(
                    key=f"workflows.failure:{item.workflow_id}:{item.occurrence}",
                    incident=item.model_copy(update={"regressions": (case,)}),
                )
            )
        elif source.comparison and not source.audit_id and source.run_id:
            review = await current(context=context, workflow_id=item.workflow_id)
            if review:
                await watchdog.confirm(
                    context=context, last=review, case=case, observed=item.evidence, run_id=source.run_id
                )
