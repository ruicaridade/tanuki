from datetime import timedelta
from decimal import Decimal
from hashlib import sha256
from uuid import UUID, uuid7

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.clock import utc_now
from tanuki.lib.engine.events import EventSink
from tanuki.plugins.automation.maintenance import acceptance, evidence, queries, verification
from tanuki.plugins.automation.maintenance.events import (
    AuditCompleted,
    AuditRequested,
    FailureDetected,
    Incident,
    MaintenanceChecked,
    RecoveryEvent,
    RepairApplied,
    RepairVerified,
    RunHealthy,
    RunInspected,
    VerificationInconclusive,
    WorkflowActivated,
)
from tanuki.plugins.automation.maintenance.policy import MaintenancePolicy
from tanuki.plugins.automation.maintenance.reviews import Reviews
from tanuki.plugins.automation.maintenance.schema import (
    MAX_SCENARIO_FIELDS,
    EffectComparison,
    EffectVerdict,
    ExpectedEffect,
    RunEvidence,
    Scenario,
)
from tanuki.plugins.automation.workflows.runs import WorkflowRuns
from tanuki.queries.bot import find_bot_by_id
from tanuki.schema.events.bot import BotTurnCompleted, BotTurnFailed, BotTurnSkipped

AUDITABLE = (
    MaintenanceChecked,
    WorkflowActivated,
    RunHealthy,
    RepairApplied,
    RepairVerified,
    VerificationInconclusive,
)


class Audits:
    def __init__(
        self,
        *,
        db: AsyncSession,
        sink: EventSink,
        policy: MaintenancePolicy,
        reviews: Reviews,
        runs: WorkflowRuns,
    ) -> None:
        self.db = db
        self.sink = sink
        self.policy = policy
        self.reviews = reviews
        self.runs = runs

    async def sample(self, event: RunInspected) -> None:
        if not self._drawn(event=event) or not await self._affordable(bot_id=event.bot_id):
            return

        review = await self.reviews.current(workflow_id=event.workflow_id)
        if review is None or not _auditable(review=review, event=event):
            return

        workflow = await self.reviews.find_maintained(incident=review.incident)
        origin = await self.sink.store.get_event(db=self.db, event_id=event.run_id)
        bot = await find_bot_by_id(db=self.db, bot_id=event.bot_id)
        if workflow is None or origin is None or bot is None:
            return

        observed = evidence.collect(trace=await self.runs.trace(workflow=workflow, origin=origin))
        if not _judgeable(incident=review.incident, observed=observed, event=event):
            return

        incident = Incident.about(
            workflow=workflow,
            user_id=event.user_id,
            occurrence=event.occurrence,
            failure="The observed result differed from the sampled expectation.",
        )
        await self.reviews.ask(
            event=AuditRequested(
                incident=incident.model_copy(
                    update={
                        "intent": review.incident.intent,
                        "expectations": review.incident.expectations,
                        "holdout": review.incident.holdout,
                        "evidence": observed,
                        "behavioural": True,
                    }
                ),
                review_id=review.id,
                run_id=event.run_id,
                comparison=event.comparison,
                correlation_id=uuid7(),
                verifier_model_id=self.policy.verifier(bot=bot),
                key=f"{AuditRequested.type}:{event.workflow_id}:{event.occurrence}",
            )
        )

    async def receive(self, event: BotTurnCompleted | BotTurnFailed | BotTurnSkipped) -> None:
        source = await self.sink.store.get_event(db=self.db, event_id=event.origin_event_id)
        if not isinstance(source, AuditRequested) or event.bot_id != source.incident.bot_id:
            return

        cost = _total_cost(source=source, event=event)
        result = AuditCompleted(
            key=f"{AuditCompleted.type}:{source.audit_id or source.id}",
            causation_id=source.audit_id or source.id,
            outcome="inconclusive",
            cost=cost,
        )
        observed = source.incident.evidence
        if not isinstance(event, BotTurnCompleted) or observed is None:
            await self.sink.emit(event=result)
            return

        if await self._stale(source=source):
            await self.sink.emit(event=result.model_copy(update={"outcome": "stale"}))
            return

        try:
            case, verdict = _verdict(source=source, text=event.text, actual=observed.outputs)
        except ValueError:
            await self.sink.emit(event=result)
            return

        if not isinstance(verdict, EffectComparison):
            outcome = "matched" if verdict else "mismatch"
            await self.sink.emit(event=result.model_copy(update={"outcome": outcome}))
            await self._settle(source=source, case=case, observed=observed, matched=verdict)
        elif cost is None or not await self._affordable(bot_id=event.bot_id):
            await self.sink.emit(event=result)
        else:
            await self._judge_content(source=source, comparison=verdict, cost=cost)

    def _drawn(self, event: RunInspected) -> bool:
        if not self.policy.audits:
            return False

        draw = int.from_bytes(sha256(event.dedupe_key.encode()).digest()[:8]) / 2**64
        return event.comparison is not None or draw < self.policy.audit_rate * event.priority

    async def _affordable(self, bot_id: UUID) -> bool:
        costs = await queries.list_audit_costs(db=self.db, bot_id=bot_id, since=utc_now() - timedelta(days=1))
        return (
            len(costs) < self.policy.audit_daily_limit
            and None not in costs
            and sum(Decimal(cost) for cost in costs if cost is not None) < self.policy.audit_daily_budget
        )

    async def _stale(self, source: AuditRequested) -> bool:
        if await self.reviews.find_maintained(incident=source.incident) is None:
            return True

        pointer = await queries.find_recovery(db=self.db, workflow_id=source.incident.workflow_id)
        return pointer != source.review_id

    async def _judge_content(
        self, source: AuditRequested, comparison: EffectComparison, cost: Decimal
    ) -> None:
        await self.reviews.ask(
            event=AuditRequested(
                incident=source.incident,
                review_id=source.review_id,
                run_id=source.run_id,
                audit_id=source.id,
                comparison=comparison,
                first_cost=cost,
                verifier_model_id=source.verifier_model_id,
                key=f"{AuditRequested.type}:content:{source.id}",
            )
        )

    async def _settle(
        self, source: AuditRequested, case: Scenario, observed: RunEvidence, matched: bool
    ) -> None:
        incident = source.incident
        if not matched:
            await self.sink.emit(
                event=FailureDetected(
                    key=f"workflows.failure:{incident.workflow_id}:{incident.occurrence}",
                    incident=incident.model_copy(update={"regressions": (case,)}),
                )
            )
        elif source.comparison and not source.audit_id and source.run_id:
            review = await self.reviews.current(workflow_id=incident.workflow_id)
            if review:
                await self.reviews.confirm(review=review, case=case, observed=observed, run_id=source.run_id)


def _auditable(review: RecoveryEvent, event: RunInspected) -> bool:
    incident = review.incident
    graph = incident.original
    if not isinstance(review, AUDITABLE) or incident.revision_id != event.revision_id:
        return False

    if isinstance(review, VerificationInconclusive) and not incident.initial:
        return False

    if graph is None or graph.code_steps or (event.comparison is None and graph.agents != graph.decisions):
        return False

    return (
        bool(incident.intent)
        and incident.plan is not None
        and incident.expectations is not None
        and incident.holdout is not None
        and all(case.observation is None for case in incident.expectations.cases + incident.holdout.cases)
    )


def _judgeable(incident: Incident, observed: RunEvidence, event: RunInspected) -> bool:
    return (
        evidence.confirms(evidence=observed)
        and incident.expectations is not None
        and observed.trigger == incident.expectations.event_type
        and (bool(observed.fields) or event.comparison is not None)
        and len(observed.fields) <= MAX_SCENARIO_FIELDS
        and evidence.REDACTED not in observed.outputs
    )


def _total_cost(
    source: AuditRequested, event: BotTurnCompleted | BotTurnFailed | BotTurnSkipped
) -> Decimal | None:
    usage = None if isinstance(event, BotTurnSkipped) else event.usage
    cost = usage.cost_usd if usage else None
    if source.audit_id is None:
        return cost

    return None if cost is None or source.first_cost is None else cost + source.first_cost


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
