from typing import ClassVar, Literal, override
from uuid import UUID

from tanuki.lib.memory import private_memory_actor
from tanuki.schema.events.base import Conversational, Event, PersonalEvent
from tanuki.schema.workflow import WorkflowResult, WorkflowStepRun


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
    title: str
    text: str
