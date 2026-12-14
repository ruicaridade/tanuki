from datetime import datetime
from decimal import Decimal
from graphlib import CycleError, TopologicalSorter
from typing import Annotated, Literal, Self
from uuid import UUID

from pydantic import Field, StringConstraints, model_validator

from tanuki.schema.access import BotAccessLevel
from tanuki.schema.base import Schema
from tanuki.schema.bot import BotListItem
from tanuki.schema.identity import UserDetail
from tanuki.schema.skill import SkillFileVersion
from tanuki.schema.subscription import (
    SubscriptionCreate,
    SubscriptionDetail,
    SubscriptionInstruction,
    SubscriptionTypeListItem,
)
from tanuki.schema.turn import TurnUsage
from tanuki.schema.workflow import StepId, WorkflowCodePolicy


class SkillFileDetail(Schema):
    text: str
    version: datetime


class SkillFileUpdate(Schema):
    text: str
    version: SkillFileVersion


class AvatarLayerDetail(Schema):
    name: str
    options: dict[str, str]


class DashboardBot(BotListItem):
    id: UUID
    level: BotAccessLevel
    builtin: bool
    portrait: str
    connections: list[str]


class ModelOption(Schema):
    id: str
    name: str


class TriggerOption(SubscriptionTypeListItem):
    scope: Literal["personal", "bot", "workspace"] | None = None
    boolean_fields: tuple[str, ...] = ()
    reply: bool
    reply_result: bool = False
    requires_connection: bool
    external_delivery: bool = False


class SignInDetail(Schema):
    oidc: bool


class WorkflowActionOption(Schema):
    label: str | None
    title_label: str | None
    requires_connection: bool
    returns_result: bool


class WorkspaceDetail(Schema):
    logout_path: str | None = None
    user: UserDetail
    bots: list[DashboardBot]
    models: list[ModelOption]
    default_model: str
    tools: list[str]
    plugins: list[str]
    triggers: list[TriggerOption]
    workflow_code: WorkflowCodePolicy | None = None
    actions: dict[str, WorkflowActionOption] = Field(default_factory=dict)
    destinations: dict[str, str] = Field(default_factory=dict)


class NotificationListItem(Schema):
    id: UUID
    bot_id: UUID
    occurred_at: datetime
    title: str
    text: str


class EventListItem(Schema):
    id: UUID
    bot_id: UUID
    type: str
    occurred_at: datetime
    correlation_id: UUID


UsageDays = Annotated[int, Field(ge=1, le=30)]


class TurnScope(Schema):
    bot_ids: list[str]
    editable: list[str]
    since: datetime | None


class UsageListItem(Schema):
    bot_id: UUID | None
    turns: int
    metered: int
    priced: int
    input_tokens: int
    output_tokens: int
    cost_usd: Decimal | None


class UsageDetail(Schema):
    total: UsageListItem
    bots: list[UsageListItem]


class TurnListItem(Schema):
    id: UUID
    bot_id: UUID
    source: str
    occurred_at: datetime
    completed_at: datetime | None
    outcome: str | None
    prompt: str | None
    trigger: str
    private: bool
    usage: TurnUsage | None
    correlation_id: UUID
    origin_id: UUID
    subscription_id: UUID | None


Coordinate = Annotated[int, Field(ge=-100000, le=100000)]


class Position(Schema):
    id: StepId
    x: Coordinate
    y: Coordinate


class TriggerStep(Position):
    kind: Literal["trigger"]


class ConnectedStep(Position):
    inputs: Annotated[tuple[StepId, ...], Field(min_length=1, max_length=128)]


class AgentStep(ConnectedStep):
    kind: Literal["agent"]
    bot_id: UUID
    instruction: SubscriptionInstruction


class CodeStep(ConnectedStep):
    kind: Literal["code"]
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
                    not isinstance(step, AgentStep) or len(step.inputs) != 1
                ):
                    raise ValueError("Connect the trigger directly to an agent without other inputs.")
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

    def same_plan(self, other: Self) -> bool:
        return [step.model_copy(update={"x": 0, "y": 0}) for step in self.steps] == [
            step.model_copy(update={"x": 0, "y": 0}) for step in other.steps
        ]


class WorkflowMetadata(Schema):
    graph: WorkflowGraph | None = None
    title: Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=90)]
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


ThreadTitle = Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=100)]


class ThreadListItem(Schema):
    id: UUID
    bot_id: UUID
    title: ThreadTitle
    archived: bool
    last_message_id: UUID
    updated_at: datetime


class ThreadPatch(Schema):
    title: ThreadTitle | None = None
    archived: bool | None = None


class ChatMessageCreate(Schema):
    thread_id: UUID | None = None
    text: Annotated[str, StringConstraints(strip_whitespace=True, min_length=1, max_length=50000)]


class ChatMessageListItem(Schema):
    id: UUID
    occurred_at: datetime
    text: str
    outcome: str | None
    reply: str | None


class ThreadDetail(Schema):
    thread: ThreadListItem
    messages: list[ChatMessageListItem]
