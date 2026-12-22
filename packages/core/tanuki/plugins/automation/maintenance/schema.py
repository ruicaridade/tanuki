from datetime import datetime
from decimal import Decimal
from typing import Annotated, Literal
from uuid import UUID

from pydantic import (
    AwareDatetime,
    Field,
    JsonValue,
    RootModel,
)

from tanuki.plugins.automation.workflows.schema import Automation, ConnectionCondition, WorkflowGraph
from tanuki.schema.base import Schema
from tanuki.schema.subscription import (
    SubscriptionCondition,
    SubscriptionInstruction,
)
from tanuki.schema.workflow import StepId


class RepairStepPatch(Schema):
    id: StepId
    text: SubscriptionInstruction | None = None
    instruction: SubscriptionInstruction | None = None
    inputs: tuple[StepId, ...] | None = None
    input_conditions: dict[StepId, ConnectionCondition] | None = None


class AutomationPatch(Schema):
    event_type: str | None = None
    conditions: list[SubscriptionCondition] | None = None
    instruction: SubscriptionInstruction | None = None
    steps: tuple[RepairStepPatch, ...] = Field(default=(), max_length=128)

    def apply(self, plan: Automation) -> Automation:
        changes = {step.id: step for step in self.steps}
        if len(changes) != len(self.steps):
            raise ValueError("Patch each step once.")
        graph = plan.graph
        if changes and graph:
            steps = []
            for step in graph.steps:
                values = step.model_dump()
                if edit := changes.pop(step.id, None):
                    values.update(edit.model_dump(exclude_none=True))
                steps.append(values)
            graph = WorkflowGraph.model_validate({"steps": steps})
        if changes:
            raise ValueError("Choose existing step IDs.")
        event_filter = plan.filter
        if self.conditions is not None:
            event_filter = event_filter.model_copy(update={"conditions": self.conditions})
        return Automation(
            event_type=self.event_type if self.event_type is not None else plan.event_type,
            filter=event_filter,
            graph=graph,
            instruction=self.instruction if self.instruction is not None else plan.instruction,
        )


MAX_SCENARIO_FIELDS = 20


class Scenario(Schema):
    exact: bool = False
    decision_fields: tuple[str, ...] = ()
    tool: str | None = None
    fields: dict[str, str | int | bool | None] = Field(default_factory=dict, max_length=MAX_SCENARIO_FIELDS)
    observation: JsonValue = None
    outputs: tuple[SubscriptionInstruction, ...] = Field(max_length=12)


class Expectations(Schema):
    event_type: str = Field(min_length=1, max_length=100)
    cron: str | None = None
    timezone: str = "UTC"
    run_at: AwareDatetime | None = None
    cases: tuple[Scenario, ...] = Field(min_length=1, max_length=16)
    condition: SubscriptionCondition | None = None

    @property
    def exact(self) -> bool:
        return any(case.exact for case in self.cases)


class EffectComparison(Schema):
    case: Scenario
    actual: tuple[str, ...]
    index: int = 0


class EffectVerdict(Schema):
    matches: bool | None = Field(strict=True)


LiteralWording = Annotated[
    bool,
    Field(
        strict=True,
        description=(
            "True when the user specifies the message to deliver verbatim. False when paraphrasing "
            "is allowed. Quoted trigger values and examples alone do not prescribe message text."
        ),
    ),
]


class ExpectedEffect(Schema):
    exact: LiteralWording
    decision_fields: tuple[str, ...] = Field(default=(), max_length=MAX_SCENARIO_FIELDS)
    outputs: tuple[SubscriptionInstruction, ...] | None = Field(max_length=12)


class AcceptanceField(Schema):
    name: str
    value: str | int | bool | None


class AcceptanceInput(Schema):
    tool: str | None = None
    fields: tuple[AcceptanceField, ...] = Field(default=(), max_length=MAX_SCENARIO_FIELDS)
    observation: str | None = None
    boundary: bool = False
    outputs: tuple[SubscriptionInstruction, ...] = Field(max_length=12)

    def scenario(self) -> Scenario:
        fields = {field.name: field.value for field in self.fields}
        if len(fields) != len(self.fields):
            raise ValueError("Duplicate trigger field.")
        return Scenario(fields=fields, tool=self.tool, observation=self.observation, outputs=self.outputs)


class AcceptanceCases(Schema):
    exact: LiteralWording
    rule: Literal["unconditional", "filter", "conditional", "unclear"]
    event_type: str = Field(max_length=100)
    cron: str | None = None
    timezone: str = "UTC"
    run_at: AwareDatetime | None = None
    condition: SubscriptionCondition | None = None
    cases: tuple[AcceptanceInput, ...] = Field(max_length=5)


class ExampleFields(RootModel[dict[str, str | int | bool | None]]):
    pass


class RunEvidence(Schema):
    complete: bool = True
    trigger: str
    matched: bool | None = None
    fields: dict[str, str | int | bool | None] = Field(default_factory=dict)
    steps: dict[str, str] = Field(default_factory=dict)
    outputs: tuple[str, ...] = ()
    receipts: tuple[str, ...] = ()


class RepairLookup(Schema):
    workflow_id: UUID | None = None


class RepairRecord(Schema):
    workflow_id: UUID
    title: str
    revision_id: UUID | None
    outcome: str
    occurrence: str
    failure: str
    attempts: int
    history: tuple[str, ...]


class RepairHistory(Schema):
    records: list[RepairRecord]


class RecoveryEntry(Schema):
    event_id: UUID
    event_type: str
    occurred_at: datetime


class RecoveryDetail(Schema):
    failed_runs: int = 0
    outage_notified: bool = False
    workflow_id: UUID
    correlation_id: UUID
    status: str
    attempts: int
    cost_usd: Decimal
    events: list[RecoveryEntry]
    missed: list[str] = Field(default_factory=list)
    proposal: Automation | None = None
    approval_id: UUID | None = None
    reason: str | None = None


class WorkflowHealthListItem(Schema):
    workflow_id: UUID
    last_activity: datetime
    runs: int
    failures: int
    attempts: int
    applied: int
    approved: int
    verified: int
    notices: int
    audits: int
    matches: int
    mismatches: int
    verification_cost: Decimal = Decimal(0)
    repair_cost: Decimal = Decimal(0)
    audit_cost: Decimal = Decimal(0)
    unpriced: int = 0
