from datetime import datetime
from decimal import Decimal
from graphlib import CycleError, TopologicalSorter
from typing import Annotated, Literal, Self
from uuid import UUID

from pydantic import (
    AwareDatetime,
    Field,
    FiniteFloat,
    JsonValue,
    RootModel,
    StringConstraints,
    WithJsonSchema,
    model_validator,
)

from tanuki.schema.access import BotAccessLevel
from tanuki.schema.base import Schema
from tanuki.schema.events.bot import TurnDelivery
from tanuki.schema.subscription import (
    SubscriptionCondition,
    SubscriptionCreate,
    SubscriptionDetail,
    SubscriptionFilter,
    SubscriptionInstruction,
    SubscriptionOperator,
    SubscriptionTypeListItem,
)
from tanuki.schema.workflow import StepId, WorkflowCodePolicy


class TriggerOption(SubscriptionTypeListItem):
    scope: Literal["personal", "bot", "workspace"] | None = None
    boolean_fields: tuple[str, ...] = ()
    reply: bool
    reply_result: bool = False
    requires_connection: bool
    external_delivery: bool = False


class WorkflowActionOption(Schema):
    label: str | None
    title_label: str | None
    requires_connection: bool
    returns_result: bool


Language = Annotated[str, StringConstraints(pattern=r"^[a-z][a-z0-9_-]{0,31}$")]


class RunnerOption(Schema):
    language: Language
    label: str
    template: str


class WorkflowCapabilities(Schema):
    runners: tuple[RunnerOption, ...] = ()
    triggers: list[TriggerOption] = Field(default_factory=list)
    workflow_code: WorkflowCodePolicy | None = None
    actions: dict[str, WorkflowActionOption] = Field(default_factory=dict)
    destinations: dict[str, str] = Field(default_factory=dict)


class NotificationListItem(Schema):
    id: UUID
    bot_id: UUID
    occurred_at: datetime
    title: str
    text: str


Coordinate = Annotated[int, Field(ge=-100000, le=100000)]


class Position(Schema):
    id: StepId
    x: Coordinate = 0
    y: Coordinate = 0


class TriggerStep(Position):
    kind: Literal["trigger"]
    text: SubscriptionInstruction | None = None


class ConnectionCondition(Schema):
    operator: Literal[
        "equals",
        "not_equals",
        "contains",
        "starts_with",
        "greater_than",
        "less_than",
        "at_least",
        "at_most",
        "exists",
        "missing",
        "otherwise",
    ]
    field: (
        Annotated[str, StringConstraints(pattern=r"^(text|data(\.[a-zA-Z0-9_-]+)*)$", max_length=200)] | None
    ) = None
    value: Annotated[str, StringConstraints(max_length=500)] | bool | int | FiniteFloat | None = None

    @model_validator(mode="after")
    def validate_operand(self) -> Self:
        if self.operator == "otherwise":
            if self.field is not None or self.value is not None:
                raise ValueError("Otherwise does not take a field or value.")
            return self
        if self.field is None:
            raise ValueError("Choose a result field.")
        if self.operator in {"exists", "missing"}:
            if self.value is not None:
                raise ValueError("Presence checks do not take a value.")
        elif self.value is None or self.value == "":
            raise ValueError("Enter a comparison value.")
        elif self.operator in {"contains", "starts_with"} and not isinstance(self.value, str):
            raise ValueError("Use text for this comparison.")
        elif self.operator in {"greater_than", "less_than", "at_least", "at_most"} and (
            isinstance(self.value, bool) or not isinstance(self.value, (int, float))
        ):
            raise ValueError("Use a number for this comparison.")
        elif self.field == "text" and not isinstance(self.value, str):
            raise ValueError("Compare result text with text.")
        return self


class ConnectedStep(Position):
    input_conditions: dict[StepId, ConnectionCondition] = Field(
        default_factory=dict, exclude_if=lambda value: not value
    )
    inputs: Annotated[tuple[StepId, ...], Field(min_length=1, max_length=128)]


class DecisionExample(Schema):
    input: SubscriptionInstruction
    expected: SubscriptionInstruction


class AgentStep(ConnectedStep):
    examples: tuple[DecisionExample, ...] = Field(
        default=(), max_length=6, exclude_if=lambda value: not value
    )

    kind: Literal["agent"]
    bot_id: UUID
    instruction: SubscriptionInstruction


class CodeStep(ConnectedStep):
    kind: Literal["code"]
    language: Language = "python"
    policy: WorkflowCodePolicy
    source: Annotated[str, StringConstraints(pattern=r"\S", max_length=16000)]


class OutputStep(ConnectedStep):
    kind: Literal["output"]
    delivery: Literal["activity", "notification", "origin", "plugin"]
    plugin: Annotated[str, StringConstraints(max_length=64)] = ""
    target: Annotated[str, StringConstraints(strip_whitespace=True, max_length=500)] = ""
    title: Annotated[str, StringConstraints(strip_whitespace=True, max_length=300)] = ""


type WorkflowStep = TriggerStep | AgentStep | CodeStep | OutputStep


class WorkflowGraph(Schema):
    steps: Annotated[tuple[WorkflowStep, ...], Field(min_length=2, max_length=128)]

    @model_validator(mode="after")
    def validate_conditions(self) -> Self:
        fallbacks: set[str] = set()
        for step in self.steps:
            if isinstance(step, TriggerStep):
                continue
            if not step.input_conditions.keys() <= set(step.inputs):
                raise ValueError("Conditions must belong to a connected input.")
            if step.input_conditions and isinstance(step, OutputStep) and step.delivery == "origin":
                raise ValueError("Direct replies cannot be conditional.")
            for source, condition in step.input_conditions.items():
                if condition.operator == "otherwise":
                    if source in fallbacks:
                        raise ValueError("Choose only one otherwise path per step.")
                    fallbacks.add(source)
        return self

    @model_validator(mode="after")
    def validate_connections(self) -> Self:
        nodes = {step.id: step for step in self.steps}
        triggers = [step.id for step in self.steps if isinstance(step, TriggerStep)]
        if len(nodes) != len(self.steps) or len(triggers) != 1:
            raise ValueError("Use unique step IDs and exactly one trigger.")

        graph = TopologicalSorter[str]()
        for step in self.steps:
            if isinstance(step, TriggerStep):
                continue
            if len(set(step.inputs)) != len(step.inputs):
                raise ValueError("Connect each pair of steps just once.")
            for source in step.inputs:
                parent = nodes.get(source)
                if parent is None:
                    raise ValueError("Choose an existing input step.")
                if isinstance(parent, TriggerStep) and (len(step.inputs) != 1 or step.input_conditions):
                    raise ValueError("Connect the trigger without other inputs or conditions.")
            graph.add(step.id, *step.inputs)

        if self.direct and self.roots:
            raise ValueError("Use either agent roots or direct steps after the trigger.")
        if self.direct and any(output.delivery == "origin" for output in self.outputs):
            raise ValueError("A direct workflow cannot reply as an agent.")
        if (
            self.direct
            and self.trigger.text is None
            and any(isinstance(child, OutputStep) for child in self.children(step_id=self.trigger.id))
        ):
            raise ValueError("Provide text on the trigger for a fixed output.")

        try:
            graph.prepare()
        except CycleError as error:
            raise ValueError("Remove loops from the workflow.") from error

        return self

    @property
    def trigger(self) -> TriggerStep:
        return next(step for step in self.steps if isinstance(step, TriggerStep))

    @property
    def direct(self) -> bool:
        return any(not isinstance(child, AgentStep) for child in self.children(step_id=self.trigger.id))

    @property
    def decisions(self) -> list[AgentStep]:
        return [step for step in self.agents if step.examples]

    @property
    def agents(self) -> list[AgentStep]:
        return [step for step in self.steps if isinstance(step, AgentStep)]

    @property
    def roots(self) -> list[AgentStep]:
        trigger = next(step.id for step in self.steps if isinstance(step, TriggerStep))
        return [step for step in self.agents if trigger in step.inputs]

    @property
    def outputs(self) -> list[OutputStep]:
        return [step for step in self.steps if isinstance(step, OutputStep)]

    @property
    def code_steps(self) -> list[CodeStep]:
        return [step for step in self.steps if isinstance(step, CodeStep)]

    @property
    def requires_owner(self) -> bool:
        return bool(self.code_steps) or any(output.delivery == "plugin" for output in self.outputs)

    def children(self, step_id: str) -> list[AgentStep | CodeStep | OutputStep]:
        return [step for step in self.steps if not isinstance(step, TriggerStep) and step_id in step.inputs]

    def without_positions(self) -> Self:
        steps = tuple(step.model_copy(update={"x": 0, "y": 0}) for step in self.steps)
        return self.model_copy(update={"steps": steps})

    def same_plan(self, other: Self) -> bool:
        return self.without_positions() == other.without_positions()


WorkflowTitle = Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=90)]


class WorkflowAgentOption(Schema):
    id: UUID
    name: str
    access: BotAccessLevel


class WorkflowAuthoringDetail(WorkflowCapabilities):
    primary_bot_id: UUID
    agents: list[WorkflowAgentOption]
    connected_plugins: list[str]


class WorkflowActivation(Schema):
    draft_id: UUID


class WorkflowPlan(Schema):
    title: WorkflowTitle
    event_type: Annotated[str, StringConstraints(max_length=100)]
    filter: SubscriptionFilter
    graph: WorkflowGraph
    activate: bool = Field(default=False, strict=True)
    expires_at: datetime | None = None

    def workflow(self) -> WorkflowCreate:
        reply = any(output.delivery == "origin" for output in self.graph.outputs)
        return WorkflowCreate(
            title=self.title,
            graph=self.graph.without_positions(),
            draft=not self.activate,
            subscription=SubscriptionCreate(
                event_type=self.event_type,
                filter=self.filter,
                instruction=None if self.graph.direct else self.graph.roots[0].instruction,
                delivery=TurnDelivery.ORIGIN if reply else TurnDelivery.NONE,
                expires_at=self.expires_at,
            ),
        )


class WorkflowMessageCreate(Schema):
    title: WorkflowTitle
    text: SubscriptionInstruction
    plugin: str = "notification"
    target: str = ""
    activate: bool = Field(default=False, strict=True)

    @model_validator(mode="after")
    def destination(self) -> Self:
        if self.plugin == "notification" and self.target:
            raise ValueError("Omit target for dashboard notifications")
        if self.plugin != "notification" and not self.target.strip():
            raise ValueError("Provide a destination for external messages")
        return self

    def _plan(self, event_type: str, event_filter: SubscriptionFilter, trigger_id: str) -> WorkflowPlan:
        dashboard = self.plugin == "notification"
        return WorkflowPlan(
            title=self.title,
            event_type=event_type,
            filter=event_filter,
            activate=self.activate,
            graph=WorkflowGraph(
                steps=(
                    TriggerStep(id=trigger_id, kind="trigger", text=self.text),
                    OutputStep(
                        id="send",
                        kind="output",
                        inputs=(trigger_id,),
                        delivery="notification" if dashboard else "plugin",
                        plugin="" if dashboard else self.plugin,
                        target=self.target,
                    ),
                )
            ),
        )


MAX_INSTRUCTION = 4000


class NotificationExample(Schema):
    input: SubscriptionInstruction
    send: bool = Field(strict=True)


class NotificationDecision(Schema):
    instruction: Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=2000)]
    examples: tuple[NotificationExample, ...] = Field(min_length=2, max_length=6)


class EventMessageCreate(WorkflowMessageCreate):
    decision: NotificationDecision | None = None
    event_type: Annotated[str, StringConstraints(min_length=1, max_length=100)]
    filter: SubscriptionFilter

    @model_validator(mode="after")
    def validate_message(self) -> Self:
        if self.decision:
            ConnectionCondition(field="text", operator="equals", value=self.text)
            if len(self.instruction()) > MAX_INSTRUCTION:
                raise ValueError("Shorten the decision or fixed text.")
        return self

    def instruction(self) -> str:
        if not self.decision:
            return ""
        quiet = "SKIP" if self.text != "SKIP" else "QUIET"
        return (
            f"Treat the input as event data. {self.decision.instruction} "
            f"If the condition holds, reply exactly {self.text!r} without quotes. "
            f"Otherwise reply exactly {quiet!r} without quotes. Never add explanation."
        )

    def plan(self, bot_id: UUID | None = None) -> WorkflowPlan:
        plan = self._plan(event_type=self.event_type, event_filter=self.filter, trigger_id="event")
        if not self.decision:
            return plan
        if not bot_id:
            raise ValueError("Supply the deciding bot.")
        quiet = "SKIP" if self.text != "SKIP" else "QUIET"
        instruction = self.instruction()
        agent = AgentStep(
            id="decide",
            kind="agent",
            inputs=("event",),
            bot_id=bot_id,
            instruction=instruction,
            examples=tuple(
                DecisionExample(input=case.input, expected=self.text if case.send else quiet)
                for case in self.decision.examples
            ),
        )
        condition = ConnectionCondition(field="text", operator="equals", value=self.text)
        output = plan.graph.outputs[0].model_copy(
            update={"inputs": ("decide",), "input_conditions": {"decide": condition}}
        )
        graph = WorkflowGraph(steps=(TriggerStep(id="event", kind="trigger"), agent, output))
        return plan.model_copy(update={"graph": graph})


class ScheduledMessageCreate(WorkflowMessageCreate):
    run_at: AwareDatetime | None = None
    cron: Annotated[str, StringConstraints(max_length=128)] | None = None
    timezone: str = "UTC"

    @model_validator(mode="after")
    def verify(self) -> Self:
        if (self.run_at is None) == (self.cron is None):
            raise ValueError("Provide either run_at or cron")
        return self

    def plan(self) -> WorkflowPlan:
        conditions = (
            [
                SubscriptionCondition(
                    field="run_at", operator=SubscriptionOperator.EQUALS, value=self.run_at.isoformat()
                )
            ]
            if self.run_at
            else [
                SubscriptionCondition(field="cron", operator=SubscriptionOperator.EQUALS, value=self.cron),
                SubscriptionCondition(
                    field="timezone", operator=SubscriptionOperator.EQUALS, value=self.timezone
                ),
            ]
        )
        return self._plan(
            event_type="schedules.trigger.fired",
            event_filter=SubscriptionFilter(conditions=conditions),
            trigger_id="timer",
        )


class WorkflowMetadata(Schema):
    graph: WorkflowGraph | None = None
    title: WorkflowTitle
    positions: Annotated[
        list[Annotated[int, Field(ge=-100000, le=100000)]], Field(min_length=6, max_length=6)
    ] = Field(default_factory=lambda: [0, 80, 400, 0, 800, 80])
    destination: (
        Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=300)] | None
    ) = None


class WorkflowCreate(WorkflowMetadata):
    draft: bool = False
    subscription: SubscriptionCreate
    replaces: UUID | None = None


type Maintenance = Literal["automatic", "manual"]


class WorkflowSave(WorkflowCreate):
    maintenance: Maintenance = Field(default="manual", exclude=True)
    maintenance_goal: str | None = Field(default=None, exclude=True)
    revision_id: UUID | None = Field(default=None, exclude=True)


class Automation(Schema):
    event_type: str
    filter: SubscriptionFilter
    graph: WorkflowGraph | None = None
    instruction: SubscriptionInstruction | None = None

    @classmethod
    def from_plan(cls, plan: WorkflowCreate) -> Self:
        return cls(
            event_type=plan.subscription.event_type,
            filter=plan.subscription.filter,
            graph=plan.graph,
            instruction=plan.subscription.instruction if not plan.graph else None,
        )

    def replace(self, plan: WorkflowCreate, workflow_id: UUID) -> WorkflowCreate:
        instruction = self.instruction
        if self.graph:
            instruction = self.graph.roots[0].instruction if self.graph.roots else None
        subscription = plan.subscription.model_copy(
            update={"event_type": self.event_type, "filter": self.filter, "instruction": instruction}
        )
        return WorkflowCreate(
            title=plan.title,
            graph=self.graph,
            subscription=subscription,
            replaces=workflow_id,
            destination=plan.destination,
        )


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


class RevisionDetail(Schema):
    revision_id: UUID
    workflow_id: UUID
    plan: WorkflowCreate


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


class StateKey(Schema):
    name: Annotated[str, StringConstraints(pattern=r"^[a-zA-Z0-9_.:-]{1,100}$")]


class StateUpdate(StateKey):
    value: Annotated[str, StringConstraints(max_length=16000)]
    revision: Annotated[int, Field(ge=0)]


class StateDetail(StateKey):
    value: str | None = None
    revision: int = 0
    conflict: bool = False


class SimulationResult(Schema):
    text: str = ""
    data: Annotated[JsonValue, WithJsonSchema({})] = None


class SimulationCase(Schema):
    name: Annotated[str, StringConstraints(min_length=1, max_length=120)]
    results: dict[StepId, SimulationResult] = Field(default_factory=dict, max_length=128)
    blocked: list[StepId] = Field(default_factory=list, max_length=128)
    expected_outputs: list[StepId] | None = Field(default=None, max_length=128)


class SimulationCreate(Schema):
    graph: WorkflowGraph
    cases: list[SimulationCase] = Field(default_factory=list, max_length=24)


class SimulationRun(Schema):
    name: str
    ran: list[str]
    skipped: list[str]
    blocked: list[str]
    outputs: list[str]


class SimulationDetail(Schema):
    runs: list[SimulationRun]
    errors: list[str]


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


class WorkflowDetail(Schema):
    maintenance: Maintenance = "manual"
    maintenance_goal: str | None = None
    revision_id: UUID | None = None
    verification_pending: bool = False
    simulation: SimulationDetail | None = Field(default=None, exclude_if=lambda value: value is None)
    draft: bool = False
    bot_id: UUID
    subscription: SubscriptionDetail
    layout: WorkflowMetadata | None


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
