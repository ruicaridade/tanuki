from abc import abstractmethod
from typing import Protocol
from uuid import UUID

from tanuki.models.bot import Bot
from tanuki.models.user import User
from tanuki.plugins.automation.workflows.schema import (
    Automation,
    CodeStep,
    NotificationListItem,
    RecoveryDetail,
    RepairHistory,
    RevisionDetail,
    StateDetail,
    StateUpdate,
    WorkflowAuthoringDetail,
    WorkflowDetail,
    WorkflowHealthListItem,
    WorkflowPlan,
    WorkflowSave,
)
from tanuki.schema.workflow import WorkflowInvocation, WorkflowResult


class WorkflowProtocol(Protocol):
    @abstractmethod
    async def health(self, user: User, days: int) -> list[WorkflowHealthListItem]: ...

    @abstractmethod
    async def repair_history(
        self, bot: Bot, user: User, visibility: str, workflow_id: UUID | None
    ) -> RepairHistory: ...

    @abstractmethod
    async def revisions(self, user: User, workflow_id: UUID) -> list[RevisionDetail]: ...

    @abstractmethod
    async def approve(self, user: User, workflow_id: UUID, approval_id: UUID) -> None: ...

    @abstractmethod
    async def recovery(self, user: User, workflow_id: UUID) -> RecoveryDetail | None: ...

    @abstractmethod
    async def state(
        self, workflow_id: UUID, bot_id: UUID, name: str, change: StateUpdate | None = None
    ) -> StateDetail: ...

    @abstractmethod
    async def authoring(self, bot: Bot, user: User) -> WorkflowAuthoringDetail: ...

    @abstractmethod
    async def create_for_bot(self, bot: Bot, user: User, plan: WorkflowPlan) -> WorkflowDetail: ...

    @abstractmethod
    async def activate_for_bot(self, bot: Bot, user: User, draft_id: UUID) -> WorkflowDetail: ...

    @abstractmethod
    async def workflows(self, user: User) -> list[WorkflowDetail]: ...

    @abstractmethod
    async def discard(self, bot: Bot, user: User, draft_id: UUID) -> None: ...

    @abstractmethod
    async def apply_revision(
        self, bot: Bot, user: User, workflow_id: UUID, revision_id: UUID, plan: Automation
    ) -> WorkflowDetail: ...

    @abstractmethod
    async def save(self, bot: Bot, user: User, draft: WorkflowSave) -> WorkflowDetail: ...

    @abstractmethod
    async def notifications(self, user: User) -> list[NotificationListItem]: ...


class WorkflowCodeProtocol(Protocol):
    @abstractmethod
    def supports(self, step: CodeStep) -> bool: ...

    @abstractmethod
    async def run(self, step: CodeStep, invocation: WorkflowInvocation) -> WorkflowResult | None: ...
