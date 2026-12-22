from enum import StrEnum
from typing import ClassVar, Literal, override
from uuid import UUID

from tanuki.lib.memory import private_memory_actor
from tanuki.schema.events.base import BotEvent, Conversational, Event, PersonalEvent
from tanuki.schema.workflow import WorkflowResult, WorkflowStepRun


class BlockReason(StrEnum):
    ACCESS_DENIED = "access_denied"
    BOT_PAUSED = "bot_paused"
    EXPIRED = "expired"
    UNDECLARED_LABEL = "undeclared_label"
    PRIVATE_CONVERSATION = "private_conversation"
    INPUT_UNAVAILABLE = "input_unavailable"
    CODE_UNAVAILABLE = "code_unavailable"
    UNDELIVERABLE = "undeliverable"


class WorkflowSaved(BotEvent):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "dashboard.workflow.saved"
    subscription_id: UUID
    draft: bool = False
    user_id: UUID


class WorkflowReviewRequested(BotEvent):
    starts_workflows: ClassVar[bool] = False
    type: ClassVar[str] = "workflows.review.requested"
    workflow_id: UUID
    revision_id: UUID
    authoring_conversation: str | None = None


class DraftDeleted(BotEvent):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "dashboard.draft.deleted"
    draft_id: UUID
    user_id: UUID


class StepReady(Conversational, BotEvent):
    background: ClassVar[bool] = True
    type: ClassVar[str] = "dashboard.step.requested"
    counts_as_hop: ClassVar[bool] = False
    workflow_id: UUID
    run_id: UUID
    step_id: str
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
    starts_workflows: ClassVar[bool] = False
    type: ClassVar[str] = "dashboard.action.requested"
    step: WorkflowStepRun
    kind: Literal["code", "output"]
    result_ids: tuple[UUID | None, ...]


class StepSkipped(BotEvent):
    starts_workflows: ClassVar[bool] = False
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "workflows.step.skipped"
    step: WorkflowStepRun


class StepBlocked(BotEvent):
    starts_workflows: ClassVar[bool] = False
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "dashboard.step.blocked"
    step_id: str
    workflow_id: UUID
    run_id: UUID | None = None
    reason: BlockReason | None = None


class StepCompleted(BotEvent):
    starts_workflows: ClassVar[bool] = False
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "dashboard.step.completed"
    result_id: UUID
    step: WorkflowStepRun | None = None
    result: WorkflowResult | None = None


class NotificationDelivered(PersonalEvent, BotEvent):
    activity: ClassVar[bool] = True
    type: ClassVar[str] = "dashboard.notification.delivered"
    workflow_id: UUID
    watchdog: bool = False
    outage: bool = False
    title: str
    text: str


class WorkflowStateUpdated(BotEvent):
    type: ClassVar[str] = "workflows.state.updated"
    workflow_id: UUID
    name: str
    revision: int
