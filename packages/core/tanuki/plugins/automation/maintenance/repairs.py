from uuid import UUID

from pydantic import ValidationError
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.base import TanukiError
from tanuki.lib.clock import utc_now
from tanuki.lib.engine.events import EventSink
from tanuki.models.user import User
from tanuki.plugins.automation.maintenance import queries, timers
from tanuki.plugins.automation.maintenance.events import (
    SETTLED,
    ApprovalRequired,
    FailureDetected,
    Incident,
    MaintenanceChecked,
    RecoveryEvent,
    RepairApplied,
    RepairApproved,
    RepairDeferred,
    RepairExhausted,
    RepairProposal,
    RepairProposed,
    RepairRequested,
    SimulationCompleted,
    VerificationInconclusive,
    WorkflowActivated,
)
from tanuki.plugins.automation.maintenance.notices import attention_needed
from tanuki.plugins.automation.maintenance.outages import Outages
from tanuki.plugins.automation.maintenance.policy import MaintenancePolicy
from tanuki.plugins.automation.maintenance.proposals import revised
from tanuki.plugins.automation.maintenance.reviews import Reviews
from tanuki.plugins.automation.maintenance.verifier import Verifier
from tanuki.plugins.automation.workflows.errors import InvalidWorkflowError
from tanuki.plugins.automation.workflows.publisher import WorkflowPublisher
from tanuki.plugins.automation.workflows.revisions import WorkflowRevisions
from tanuki.proto import BotAccessProtocol
from tanuki.queries.bot import find_bot_by_id
from tanuki.queries.user import find_user
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.workflow import RUN_GRACE


class Repairs:
    def __init__(
        self,
        *,
        db: AsyncSession,
        sink: EventSink,
        access: BotAccessProtocol,
        policy: MaintenancePolicy,
        reviews: Reviews,
        verifier: Verifier,
        outages: Outages,
        publisher: WorkflowPublisher,
        revisions: WorkflowRevisions,
    ) -> None:
        self.db = db
        self.sink = sink
        self.access = access
        self.policy = policy
        self.reviews = reviews
        self.verifier = verifier
        self.outages = outages
        self.publisher = publisher
        self.revisions = revisions

    async def begin(self, event: FailureDetected) -> None:
        incident = event.incident
        if not incident.behavioural or await self.reviews.find_maintained(incident=incident) is None:
            await self.outages.record(event=event)
            return

        previous = await self.reviews.current(workflow_id=incident.workflow_id)
        if previous and previous.incident.revision_id == incident.revision_id:
            if not self._reopens(previous=previous):
                return
            incident = self._carry_over(previous=previous, incident=incident)

        await self.verifier.reproduce(incident=incident)

    async def request(self, incident: Incident, error: str) -> None:
        incident = incident.noting(note=error[:1500])
        if self.policy.exhausted(incident=incident):
            await self.reviews.move(event=RepairExhausted(incident=incident))
            return

        await self.reviews.ask(
            event=RepairRequested(
                incident=incident.model_copy(update={"attempt": incident.attempt + 1, "observed": ()})
            )
        )

    async def receive(self, source: RepairRequested, text: str) -> None:
        incident = source.incident
        proposal = None
        try:
            proposal = RepairProposal.model_validate_json(
                text.strip().removeprefix("```json").removesuffix("```").strip()
            )
        except ValidationError as error:
            feedback = " ".join(
                f"{entry['loc']}: {entry['msg']}"
                for entry in error.errors(include_input=False, include_url=False)
            )
            incident = incident.noting(note=feedback[:1200])

        await self.reviews.move(event=RepairProposed(incident=incident, proposal=proposal))

    async def consider(self, event: RepairProposed) -> None:
        if not await self.reviews.active(event=event):
            return

        incident, proposal = event.incident, event.proposal
        if proposal:
            incident = incident.noting(note=proposal.reason[:600])

        candidate = revised(incident=incident, proposal=proposal)
        if candidate:
            await self.verifier.simulate(incident=candidate)
        elif proposal and await self._can_defer(incident=incident, proposal=proposal):
            deferred = incident.model_copy(update={"candidate": incident.original})
            await self.reviews.move(event=RepairDeferred(incident=deferred))
        else:
            await self.request(
                incident=incident,
                error="Provide a revised plan preserving examples, or explain the blocker.",
            )

    async def conclude(self, event: SimulationCompleted) -> None:
        if not await self.reviews.active(event=event):
            return

        incident = event.incident
        if event.error is not None:
            if not incident.changed:
                incident = incident.model_copy(update={"baseline_failure": event.error})
            await self.request(incident=incident, error=event.error)
            return

        if not incident.initial and not incident.changed:
            reason = "The failure did not recur in isolation. Review the live run."
            await self.reviews.move(event=VerificationInconclusive(incident=incident, reason=reason))
            return

        if incident.changed and incident.baseline_failure is None:
            await self.reviews.move(event=VerificationInconclusive(incident=incident))
            return

        if await self._corrects_unverified_edit(incident=incident):
            incident = incident.model_copy(
                update={"approval": "Review the proposed correction to your unverified edit."}
            )
        if incident.approval is not None:
            await self.reviews.move(event=ApprovalRequired(incident=incident))
            return

        await self._apply(incident=incident)

    async def approve(self, user: User, workflow_id: UUID, approval_id: UUID) -> None:
        await self.revisions.find(workflow_id=workflow_id, lock=True)
        proposal = await self.reviews.current(workflow_id=workflow_id)
        if (
            not isinstance(proposal, ApprovalRequired)
            or proposal.id != approval_id
            or proposal.incident.user_id != user.id
            or proposal.incident.workflow_id != workflow_id
        ):
            raise InvalidWorkflowError(detail="This review is no longer available.")

        bot = await find_bot_by_id(db=self.db, bot_id=proposal.incident.bot_id)
        if not bot:
            raise InvalidWorkflowError()

        await self.access.require(bot=bot, user_id=user.id, level=BotAccessLevel.EDIT)
        await self.reviews.move(
            event=RepairApproved(
                incident=proposal.incident, causation_id=proposal.id, correlation_id=proposal.chain_id
            )
        )

    async def apply_approved(self, event: RepairApproved) -> None:
        if await self.reviews.active(event=event):
            await self._apply(incident=event.incident)

    async def report(self, event: RepairExhausted | ApprovalRequired | VerificationInconclusive) -> None:
        incident = event.incident
        if await self.reviews.find_maintained(incident=incident) is None:
            return

        if isinstance(event, ApprovalRequired):
            if not await self.reviews.active(event=event):
                return
            reason = f"Review the proposed change in the workflow editor. {incident.approval or ''}"
        elif isinstance(event, VerificationInconclusive):
            reason = event.reason
        else:
            limit = "budget" if self.policy.spent(incident=incident) else "limit"
            unit = "attempt" if incident.attempt == 1 else "attempts"
            reason = f"Repair {limit} reached after {incident.attempt} {unit}."

        await self.sink.emit(event=attention_needed(incident=incident, reason=reason))

    def _reopens(self, previous: RecoveryEvent) -> bool:
        if isinstance(previous, ApprovalRequired):
            return False

        if isinstance(previous, VerificationInconclusive):
            return previous.incident.initial

        if isinstance(previous, RepairExhausted):
            return not self.policy.cooling(event=previous)

        return isinstance(previous, SETTLED) or utc_now() - previous.occurred_at >= RUN_GRACE

    def _carry_over(self, previous: RecoveryEvent, incident: Incident) -> Incident:
        before = previous.incident
        if isinstance(previous, (RepairApplied, RepairDeferred)) and self.policy.cooling(event=previous):
            incident = incident.model_copy(
                update={"attempt": before.attempt, "history": before.history, "cost": before.cost}
            )

        return incident.model_copy(
            update={
                "expectations": before.expectations,
                "holdout": before.holdout,
                "regressions": incident.regressions + before.regressions,
            }
        )

    async def _can_defer(self, incident: Incident, proposal: RepairProposal) -> bool:
        if not proposal.await_next_run or proposal.instruction is not None or incident.draft:
            return False

        workflow = await self.revisions.find(workflow_id=incident.workflow_id)
        return workflow is not None and timers.recurs(workflow=workflow)

    async def _corrects_unverified_edit(self, incident: Incident) -> bool:
        return (
            incident.approval is None
            and not incident.draft
            and incident.changed
            and incident.revision_id is not None
            and not await queries.exists_verified_revision(db=self.db, revision_id=incident.revision_id)
        )

    async def _apply(self, incident: Incident) -> None:
        bot = await find_bot_by_id(db=self.db, bot_id=incident.bot_id)
        user = await find_user(db=self.db, user_id=incident.user_id)
        if not bot or not user or not incident.plan or not incident.revision_id:
            return

        if not incident.draft and not incident.changed:
            await self.reviews.move(event=MaintenanceChecked(incident=incident))
            return

        try:
            async with self.db.begin_nested():
                saved = await self.publisher.revise(
                    bot=bot,
                    user=user,
                    workflow_id=incident.workflow_id,
                    revision_id=incident.revision_id,
                    plan=incident.plan,
                )
        except TanukiError, ValueError:
            await self.request(
                incident=incident, error="Activation refused. Recheck access and configuration."
            )
            return

        applied = incident.model_copy(
            update={
                "draft": False,
                "workflow_id": saved.subscription.id,
                "original": incident.candidate,
                "revision_id": saved.revision_id,
            }
        )
        repaired = applied.baseline_failure is not None and applied.changed
        await self.reviews.move(
            event=RepairApplied(incident=applied) if repaired else WorkflowActivated(incident=applied),
            replaces=incident.workflow_id,
        )
