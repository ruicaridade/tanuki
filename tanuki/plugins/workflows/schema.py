from datetime import datetime
from graphlib import CycleError, TopologicalSorter
from typing import Annotated, Literal, Self
from uuid import UUID

from pydantic import Field, FiniteFloat, StringConstraints, model_validator

from tanuki.schema.access import BotAccessLevel
from tanuki.schema.base import Schema
from tanuki.schema.events.bot import TurnDelivery
from tanuki.schema.subscription import (
    SubscriptionCreate,
    SubscriptionDetail,
    SubscriptionFilter,
    SubscriptionInstruction,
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


class AgentStep(ConnectedStep):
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


type WorkflowStep = Annotated[TriggerStep | AgentStep | CodeStep | OutputStep, Field(discriminator="kind")]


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
                if isinstance(parent, TriggerStep) and (
                    not isinstance(step, AgentStep) or len(step.inputs) != 1 or step.input_conditions
                ):
                    raise ValueError("Connect the trigger to an agent with no other inputs or conditions.")
            graph.add(step.id, *step.inputs)

        try:
            graph.prepare()
        except CycleError as error:
            raise ValueError("Remove loops from the workflow.") from error

        return self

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
                instruction=self.graph.roots[0].instruction,
                delivery=TurnDelivery.ORIGIN if reply else TurnDelivery.NONE,
                expires_at=self.expires_at,
            ),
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


class WorkflowDetail(Schema):
    draft: bool = False
    bot_id: UUID
    subscription: SubscriptionDetail
    layout: WorkflowMetadata | None
