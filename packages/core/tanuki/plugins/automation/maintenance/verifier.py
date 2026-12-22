from uuid import UUID, uuid7

from pydantic import ValidationError
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.engine.events import EventSink
from tanuki.plugin.registry import PluginRegistry
from tanuki.plugins.automation.maintenance import acceptance, contracts, verification
from tanuki.plugins.automation.maintenance.events import (
    ExpectationsRequested,
    Incident,
    ProbeRequested,
    RepairExhausted,
    ReviewTurn,
    ScenarioRequested,
    SimulationCompleted,
    VerificationInconclusive,
    VerificationRequested,
)
from tanuki.plugins.automation.maintenance.policy import MaintenancePolicy
from tanuki.plugins.automation.maintenance.reviews import Reviews
from tanuki.plugins.automation.maintenance.schema import (
    MAX_SCENARIO_FIELDS,
    AcceptanceCases,
    EffectComparison,
    EffectVerdict,
    Expectations,
    ExpectedEffect,
    Scenario,
)
from tanuki.plugins.automation.schedules.events import ScheduleTriggered, TimerReviewRequested
from tanuki.plugins.automation.workflows.events import WorkflowReviewRequested
from tanuki.plugins.automation.workflows.library import WorkflowLibrary
from tanuki.plugins.automation.workflows.publisher import WorkflowPublisher
from tanuki.plugins.automation.workflows.revisions import WorkflowRevisions
from tanuki.plugins.automation.workflows.schema import Automation, SimulationCreate, WorkflowGraph
from tanuki.plugins.automation.workflows.simulation import simulate
from tanuki.queries.bot import find_bot_by_id
from tanuki.queries.user import find_user
from tanuki.schema.events.bot import BotTurnCompleted, BotTurnFailed, BotTurnRequested, BotTurnSkipped

MAX_ANSWER = 4000


class Verifier:
    def __init__(
        self,
        *,
        db: AsyncSession,
        sink: EventSink,
        registry: PluginRegistry,
        policy: MaintenancePolicy,
        reviews: Reviews,
        library: WorkflowLibrary,
        publisher: WorkflowPublisher,
        revisions: WorkflowRevisions,
    ) -> None:
        self.db = db
        self.sink = sink
        self.registry = registry
        self.policy = policy
        self.reviews = reviews
        self.library = library
        self.publisher = publisher
        self.revisions = revisions

    async def accept_workflow(self, event: WorkflowReviewRequested) -> None:
        await self._accept(
            workflow_id=event.workflow_id,
            revision_id=event.revision_id,
            authoring_conversation=event.authoring_conversation,
        )

    async def accept_timer(self, event: TimerReviewRequested) -> None:
        source = (
            await self.sink.store.get_event(db=self.db, event_id=event.causation_id)
            if event.causation_id
            else None
        )
        user = await find_user(db=self.db, user_id=event.user_id)
        if (
            user is None
            or not isinstance(source, BotTurnRequested)
            or source.initiator_user_id != event.user_id
            or source.bot_id != event.bot_id
        ):
            return

        revision = await self.publisher.stage(
            draft_id=event.draft_id,
            bot_id=event.bot_id,
            user=user,
            subscription=event.subscription,
            created_at=event.occurred_at,
            cause=source,
        )
        await self._accept(
            workflow_id=event.draft_id,
            revision_id=revision.id,
            authoring_conversation=source.conversation_key,
        )

    async def verify(self, event: VerificationRequested) -> None:
        if not await self.reviews.active(event=event):
            return

        incident = event.incident
        bot = await find_bot_by_id(db=self.db, bot_id=incident.bot_id)
        user = await find_user(db=self.db, user_id=incident.user_id)
        if not bot or not user:
            return

        options = await self.library.authoring(bot=bot, user=user)
        catalogue, tool_names = contracts.catalogue(
            registry=self.registry, options=options, intent=incident.intent
        )
        await self._consult(
            request=ExpectationsRequested(
                incident=incident,
                catalogue=catalogue,
                event_fields={trigger.event_type: trigger.fields for trigger in options.triggers},
                tool_names=tool_names,
            )
        )

    async def reproduce(self, incident: Incident) -> None:
        if not _reproducible(incident=incident):
            reason = "The failed input could not be safely reproduced. Review the run."
            await self.reviews.move(event=VerificationInconclusive(incident=incident, reason=reason))
            return

        if self.policy.exhausted(incident=incident):
            await self.reviews.move(event=RepairExhausted(incident=incident))
            return

        known = _known_outcomes(incident=incident)
        if (
            len({len(case.outputs) for case in known}) > 1
            or len({case.outputs for case in known if case.exact}) > 1
        ):
            reason = "Conflicting expectations for the failed input. Review the run."
            await self.reviews.move(event=VerificationInconclusive(incident=incident, reason=reason))
            return

        if known:
            case = next((case for case in known if case.exact), known[0])
            effect = ExpectedEffect(
                outputs=case.outputs, exact=case.exact, decision_fields=case.decision_fields
            )
            await self._replay(incident=incident, effect=effect)
            return

        await self._consult(
            request=ExpectationsRequested(incident=incident, occurrence_only=True, catalogue="")
        )

    async def simulate(self, incident: Incident, index: int = 0) -> None:
        graph = incident.candidate
        if graph:
            error = _structural_error(graph=graph)
            if error:
                await self.reviews.move(event=SimulationCompleted(incident=incident, error=error))
                return

            if index < len(graph.examples):
                await self._ask(event=ProbeRequested(incident=incident, index=index))
                return

        if incident.baseline_failure is not None and incident.changed:
            simplified = acceptance.simplify(item=incident)
            if simplified.candidate and not _structural_error(graph=simplified.candidate):
                incident = simplified

        await self._check_cases(incident=incident)

    async def receive(
        self, source: ReviewTurn, event: BotTurnCompleted | BotTurnFailed | BotTurnSkipped
    ) -> None:
        text = event.text if isinstance(event, BotTurnCompleted) else ""
        failure = None if isinstance(event, BotTurnCompleted) else event.reason

        if isinstance(source, ExpectationsRequested):
            await self._receive_expectations(source=source, text=text)
        elif isinstance(source, ScenarioRequested):
            await self._receive_scenario(source=source, text=text, failure=failure)
        elif isinstance(source, ProbeRequested):
            await self._receive_probe(source=source, text=text, failure=failure)

    async def retry(self, source: ExpectationsRequested, reason: str) -> None:
        incident = source.incident.noting(note=f"Verifier {source.verifier_model_id}: {reason}")
        backup = source.feedback is not None
        if self.policy.spent(incident=incident) or (backup and source.fallback_model_id is None):
            await self.reviews.move(event=VerificationInconclusive(incident=incident))
            return

        await self.reviews.ask(event=source.again(incident=incident, feedback=reason, backup=backup))

    async def _accept(self, workflow_id: UUID, revision_id: UUID, authoring_conversation: str | None) -> None:
        workflow = await self.revisions.find(workflow_id=workflow_id, lock=True)
        if workflow is None or workflow.revision is None or workflow.revision.id != revision_id:
            return

        incident = Incident.about(
            workflow=workflow,
            user_id=workflow.revision.user_id,
            occurrence="activation" if workflow.draft else f"maintenance:{revision_id}",
            failure="Verification before activation failed."
            if workflow.draft
            else "Maintenance check failed.",
        )
        await self.reviews.move(
            event=VerificationRequested(
                authoring_conversation=authoring_conversation,
                correlation_id=uuid7(),
                incident=incident.model_copy(update={"initial": True}),
            )
        )

    async def _ask(self, event: ReviewTurn) -> None:
        if self.policy.spent(incident=event.incident):
            await self.reviews.move(event=RepairExhausted(incident=event.incident))
            return

        await self.reviews.ask(event=event)

    async def _consult(self, request: ExpectationsRequested) -> None:
        bot = await find_bot_by_id(db=self.db, bot_id=request.incident.bot_id)
        if not bot:
            return

        primary = self.policy.verifier(bot=bot)
        await self._ask(
            event=request.model_copy(
                update={
                    "verifier_model_id": primary,
                    "fallback_model_id": self.policy.verifier_fallbacks.get(primary),
                }
            )
        )

    async def _replay(self, incident: Incident, effect: ExpectedEffect) -> None:
        case = acceptance.regression(item=incident, effect=effect)
        regressions = (case, *(prior for prior in incident.regressions if prior != case))
        await self._check_cases(incident=incident.model_copy(update={"regressions": regressions}))

    async def _check_cases(self, incident: Incident, index: int = 0) -> None:
        plan, expected = incident.plan, incident.expectations
        if not plan or not expected:
            await self.reviews.move(event=VerificationInconclusive(incident=incident))
            return

        error = _source_error(incident=incident, plan=plan, expected=expected)
        if error:
            await self.reviews.move(event=SimulationCompleted(incident=incident, error=error))
            return

        thorough = incident.initial or incident.changed
        cases = incident.known_cases if thorough else incident.regressions[:1]
        independent = incident.holdout.cases if incident.holdout and thorough else ()

        for number, case in enumerate(cases[index:], start=index):
            result = verification.scenario(item=incident, plan=plan, case=case, index=number)
            if isinstance(result, ScenarioRequested):
                await self._ask(event=result)
                return
            if isinstance(result, EffectComparison):
                await self._consult(
                    request=ExpectationsRequested(incident=incident, comparison=result, catalogue="")
                )
                return

            incident = incident.model_copy(update={"observed": ()})
            if result:
                if number >= len(cases) - len(independent):
                    result = "An independent check failed. Reconsider the requested behaviour and boundaries."
                await self.reviews.move(event=SimulationCompleted(incident=incident, error=result))
                return

        await self.reviews.move(event=SimulationCompleted(incident=incident))

    async def _receive_scenario(self, source: ScenarioRequested, text: str, failure: str | None) -> None:
        incident = source.incident
        if failure is not None:
            await self.reviews.move(event=VerificationInconclusive(incident=incident.noting(note=failure)))
            return

        observed = (*incident.observed, text[:MAX_ANSWER])
        await self._check_cases(
            incident=incident.model_copy(update={"observed": observed}), index=source.index
        )

    async def _receive_probe(self, source: ProbeRequested, text: str, failure: str | None) -> None:
        incident = source.incident
        if incident.candidate is None:
            return

        if failure is not None:
            incident = incident.noting(note=f"Probe could not run: {failure}")
            await self.reviews.move(event=VerificationInconclusive(incident=incident))
            return

        step, example = incident.candidate.examples[source.index]
        if text != example.expected:
            error = (
                f"Step {step.id}, example {source.index + 1} expected {example.expected!r}, "
                f"got {text[:500]!r}."
            )
            await self.reviews.move(event=SimulationCompleted(incident=incident, error=error))
            return

        await self.simulate(incident=incident, index=source.index + 1)

    async def _receive_expectations(self, source: ExpectationsRequested, text: str) -> None:
        try:
            answer = self._read(source=source, text=text)
        except ValidationError:
            await self.retry(source=source, reason="Invalid or missing structured output.")
            return
        except ValueError as error:
            await self.retry(source=source, reason=str(error)[:300])
            return

        match answer:
            case EffectVerdict():
                await self._grade(source=source, verdict=answer)
            case ExpectedEffect():
                await self._replay(incident=source.incident, effect=answer)
            case Expectations():
                await self._freeze(source=source, expected=answer)
            case str():
                await self.reviews.move(
                    event=VerificationInconclusive(incident=source.incident, reason=answer)
                )

    def _read(
        self, source: ExpectationsRequested, text: str
    ) -> EffectVerdict | ExpectedEffect | Expectations | str:
        if source.comparison:
            verdict = EffectVerdict.model_validate_json(text)
            if verdict.matches is None:
                raise ValueError("Unable to establish whether the content satisfies the request.")
            return verdict

        if source.occurrence_only:
            effect = ExpectedEffect.model_validate_json(text)
            return "Clarify the expected result for the failed input." if effect.outputs is None else effect

        spec = AcceptanceCases.model_validate_json(text)
        if spec.rule == "unclear":
            return "Confirm the intended trigger, conditions and destination."

        contracts.validate(
            registry=self.registry,
            spec=spec,
            event_fields=source.event_fields,
            tool_names=source.tool_names,
        )
        expected = acceptance.freeze(spec=spec)
        if source.incident.expectations:
            acceptance.check_holdout(primary=source.incident.expectations, holdout=expected)
        return expected

    async def _grade(self, source: ExpectationsRequested, verdict: EffectVerdict) -> None:
        incident = source.incident
        comparison = source.comparison
        if comparison is None or verdict.matches is not True:
            error = "The delivered content failed the requested meaning or literal wording."
            await self.reviews.move(event=SimulationCompleted(incident=incident, error=error))
            return

        await self._check_cases(
            incident=incident.model_copy(
                update={"observed": (), "accepted": (*incident.accepted, comparison)}
            ),
            index=comparison.index + 1,
        )

    async def _freeze(self, source: ExpectationsRequested, expected: Expectations) -> None:
        incident = source.incident
        if incident.expectations:
            await self.simulate(incident=incident.model_copy(update={"holdout": expected}))
            return

        await self._ask(event=source.again(incident=incident.model_copy(update={"expectations": expected})))


def _structural_error(graph: WorkflowGraph) -> str:
    return " ".join(simulate(request=SimulationCreate(graph=graph)).errors)


def _source_error(incident: Incident, plan: Automation, expected: Expectations) -> str:
    try:
        error = verification.timing(plan=plan, expected=expected)
    except ValueError:
        return "Invalid timer specification."

    if (
        not error
        and incident.baseline_failure is not None
        and incident.changed
        and expected.condition
        and expected.condition not in plan.filter.conditions
    ):
        return "Apply the comparison in filter.conditions. Preserve the decision examples."
    return error


def _reproducible(incident: Incident) -> bool:
    observed = incident.evidence
    return (
        observed is not None
        and observed.complete
        and observed.matched is True
        and len(observed.fields) <= MAX_SCENARIO_FIELDS
        and incident.expectations is not None
        and incident.holdout is not None
        and observed.trigger == incident.expectations.event_type
        and all(case.observation is None for case in incident.expectations.cases + incident.holdout.cases)
    )


def _known_outcomes(incident: Incident) -> list[Scenario]:
    observed = incident.evidence
    if observed is None:
        return []

    return [
        case
        for case in incident.known_cases
        if case.fields == observed.fields or observed.trigger == ScheduleTriggered.type
    ]
