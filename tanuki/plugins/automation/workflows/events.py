from datetime import datetime
from decimal import Decimal
from typing import ClassVar, Literal, override
from uuid import UUID

from pydantic import Field

from tanuki.lib.memory import private_memory_actor
from tanuki.plugins.automation.workflows.schema import (
    AcceptanceCases,
    Automation,
    AutomationPatch,
    EffectComparison,
    EffectVerdict,
    Expectations,
    ExpectedEffect,
    RunEvidence,
    Scenario,
    WorkflowGraph,
)
from tanuki.schema.base import Schema
from tanuki.schema.events.base import Conversational, Event, PersonalEvent
from tanuki.schema.subscription import SubscriptionInstruction
from tanuki.schema.workflow import WorkflowResult, WorkflowStepRun


class RunCheckRequested(Event):
    type: ClassVar[str] = "workflows.check.requested"
    workflow_id: UUID
    run_id: UUID
    request_id: UUID | None = None


class RunInspected(PersonalEvent):
    type: ClassVar[str] = "workflows.run.inspected"
    workflow_id: UUID
    family_id: UUID
    bot_id: UUID
    revision_id: UUID | None
    run_id: UUID
    occurrence: str
    title: str
    priority: int = 0
    comparison: EffectComparison | None = None


class AuditCompleted(Event):
    type: ClassVar[str] = "workflows.audit.completed"
    outcome: Literal["matched", "mismatch", "inconclusive", "stale"]
    cost: Decimal | None


class WorkflowSaved(Event):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "dashboard.workflow.saved"
    bot_id: UUID
    subscription_id: UUID
    draft: bool = False
    user_id: UUID


class DraftDeleted(Event):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "dashboard.draft.deleted"
    bot_id: UUID
    draft_id: UUID
    user_id: UUID


class StepReady(Conversational):
    background: ClassVar[bool] = True
    type: ClassVar[str] = "dashboard.step.requested"
    counts_as_hop: ClassVar[bool] = False
    workflow_id: UUID
    run_id: UUID
    step_id: str
    bot_id: UUID
    result_ids: tuple[UUID | None, ...]
    route: str
    trigger_type: str | None = None
    trigger_details: str | None = None

    @property
    @override
    def conversation_key(self) -> str:
        return f"step:{self.id}"

    @property
    @override
    def actor_id(self) -> str:
        return self.conversation_key

    @property
    @override
    def memory_actor_id(self) -> str:
        return private_memory_actor(self.conversation_key)

    @property
    @override
    def author_bot_id(self) -> UUID | None:
        return None


class ActionRequested(Event):
    type: ClassVar[str] = "dashboard.action.requested"
    step: WorkflowStepRun
    kind: Literal["code", "output"]
    result_ids: tuple[UUID | None, ...]


class StepSkipped(Event):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "workflows.step.skipped"
    bot_id: UUID
    step: WorkflowStepRun


class StepBlocked(Event):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "dashboard.step.blocked"
    bot_id: UUID
    step_id: str
    workflow_id: UUID
    run_id: UUID | None = None


class StepCompleted(Event):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "dashboard.step.completed"
    bot_id: UUID
    result_id: UUID
    step: WorkflowStepRun | None = None
    result: WorkflowResult | None = None


class NotificationDelivered(PersonalEvent):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "dashboard.notification.delivered"
    bot_id: UUID
    workflow_id: UUID
    watchdog: bool = False
    title: str
    text: str


class WorkflowStateUpdated(Event):
    type: ClassVar[str] = "workflows.state.updated"
    workflow_id: UUID
    bot_id: UUID
    name: str
    revision: int


class RepairProposal(Schema):
    patch: AutomationPatch | None = None
    reason: SubscriptionInstruction
    plan: Automation | None = None
    step_id: str | None = None
    instruction: SubscriptionInstruction | None = None
    await_next_run: bool = False


class Incident(Schema):
    workflow_id: UUID
    bot_id: UUID
    user_id: UUID
    occurrence: str
    title: str
    failure: str
    run_at: datetime | None = None
    attempt: int = 0
    cost: Decimal = Decimal(0)
    history: tuple[str, ...] = ()
    draft: bool = False
    original: WorkflowGraph | None = None
    candidate: WorkflowGraph | None = None
    intent: str = ""
    revision_id: UUID | None = None
    family_id: UUID | None = None
    base: Automation | None = None
    plan: Automation | None = None
    expectations: Expectations | None = None
    holdout: Expectations | None = None
    evidence: RunEvidence | None = None
    behavioural: bool = False
    regressions: tuple[Scenario, ...] = ()
    baseline_failure: str | None = None
    approval: str | None = None
    observed: tuple[str, ...] = ()
    accepted: tuple[EffectComparison, ...] = ()
    initial: bool = False


class RecoveryEvent(Event):
    activity: ClassVar[bool] = True
    incident: Incident


class OutageUpdated(RecoveryEvent):
    type: ClassVar[str] = "workflows.outage.updated"
    first_failure: UUID | None = None
    recent: tuple[datetime, ...] = ()
    failed_runs: int
    failed_steps: tuple[str, ...]
    through: datetime
    notified: bool


class FailureDetected(RecoveryEvent):
    type: ClassVar[str] = "workflows.failure.detected"


class VerificationRequested(RecoveryEvent):
    authoring_conversation: str | None = None
    type: ClassVar[str] = "workflows.verification.requested"


class ReviewTurn(RecoveryEvent, Conversational):
    isolated: Literal[True] = True
    background: ClassVar[bool] = True
    counts_as_hop: ClassVar[bool] = False

    @property
    def route(self) -> str:
        return f"{self.incident.bot_id}:{self.incident.user_id}"

    @property
    @override
    def conversation_key(self) -> str:
        return f"review:{self.id}"

    @property
    @override
    def actor_id(self) -> str:
        return self.conversation_key

    @property
    @override
    def memory_actor_id(self) -> str:
        return private_memory_actor(self.conversation_key)

    @property
    @override
    def author_bot_id(self) -> None:
        return None


class ExpectationsRequested(ReviewTurn):
    catalogue: str
    comparison: EffectComparison | None = None
    occurrence_only: bool = False
    feedback: str | None = None
    tool_names: tuple[str, ...] = ()
    event_fields: dict[str, list[str]] = Field(default_factory=dict)
    verifier_model_id: str | None = None
    fallback_model_id: str | None = None

    @property
    @override
    def isolated_output_type(self) -> type[AcceptanceCases] | type[ExpectedEffect] | type[EffectVerdict]:
        if self.comparison:
            return EffectVerdict
        return ExpectedEffect if self.occurrence_only else AcceptanceCases

    type: ClassVar[str] = "workflows.expectations.requested"

    @property
    @override
    def isolated_model_id(self) -> str | None:
        return self.verifier_model_id


class AuditRequested(ExpectationsRequested):
    type: ClassVar[str] = "workflows.audit.requested"
    occurrence_only: Literal[True] = True
    catalogue: str = ""
    review_id: UUID
    run_id: UUID | None = None
    audit_id: UUID | None = None
    first_cost: Decimal | None = None

    @property
    @override
    def conversation_key(self) -> str:
        return f"audit:{self.id}"


class ScenarioRequested(ReviewTurn):
    type: ClassVar[str] = "workflows.scenario.requested"
    index: int
    instruction: str
    sample: str


class RepairRequested(ReviewTurn):
    type: ClassVar[str] = "workflows.repair.requested"


class ProbeRequested(ReviewTurn):
    type: ClassVar[str] = "workflows.probe.requested"
    index: int


class RepairProposed(RecoveryEvent):
    type: ClassVar[str] = "workflows.repair.proposed"
    proposal: RepairProposal | None


class SimulationCompleted(RecoveryEvent):
    type: ClassVar[str] = "workflows.simulation.completed"
    error: str | None = None


class VerificationInconclusive(RecoveryEvent):
    type: ClassVar[str] = "workflows.verification.inconclusive"
    reason: str = "Verification could not finish. Review the workflow and its checks."


class MaintenanceChecked(RecoveryEvent):
    type: ClassVar[str] = "workflows.maintenance.checked"


class WorkflowActivated(RecoveryEvent):
    type: ClassVar[str] = "workflows.activation.completed"


class RunHealthy(RecoveryEvent):
    type: ClassVar[str] = "workflows.run.completed"
    run_id: UUID


class ApprovalRequired(RecoveryEvent):
    type: ClassVar[str] = "workflows.approval.requested"


class RepairApproved(RecoveryEvent):
    type: ClassVar[str] = "workflows.repair.approved"


class RepairApplied(RecoveryEvent):
    type: ClassVar[str] = "workflows.repair.applied"


class RepairDeferred(RecoveryEvent):
    type: ClassVar[str] = "workflows.repair.deferred"


class RepairVerified(RecoveryEvent):
    confirmation: RunEvidence | None = None
    run_id: UUID
    type: ClassVar[str] = "workflows.repair.verified"


class RepairExhausted(RecoveryEvent):
    type: ClassVar[str] = "workflows.repair.exhausted"


class OutageCheckRequested(Event):
    type: ClassVar[str] = "workflows.outage.requested"
    workflow_id: UUID
    revision_id: UUID | None
    first_failure: UUID


class ReviewExpired(Event):
    type: ClassVar[str] = "workflows.review.expired"
    workflow_id: UUID
    review_id: UUID


RECOVERY_EVENTS = (
    OutageCheckRequested,
    OutageUpdated,
    VerificationInconclusive,
    MaintenanceChecked,
    WorkflowActivated,
    RunHealthy,
    ApprovalRequired,
    RepairApproved,
    ExpectationsRequested,
    ScenarioRequested,
    FailureDetected,
    VerificationRequested,
    RepairRequested,
    ProbeRequested,
    ReviewExpired,
    RepairProposed,
    SimulationCompleted,
    RepairApplied,
    RepairDeferred,
    RepairVerified,
    RepairExhausted,
)
