from abc import abstractmethod
from typing import Protocol
from uuid import UUID

from tanuki.models.bot import Bot
from tanuki.models.user import User
from tanuki.plugins.workflows.schema import (
    CodeStep,
    NotificationListItem,
    WorkflowAuthoringDetail,
    WorkflowCreate,
    WorkflowDetail,
    WorkflowPlan,
)
from tanuki.schema.workflow import WorkflowInvocation, WorkflowResult


class WorkflowProtocol(Protocol):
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
    async def save(self, bot: Bot, user: User, draft: WorkflowCreate) -> WorkflowDetail: ...

    @abstractmethod
    async def notifications(self, user: User) -> list[NotificationListItem]: ...


class WorkflowCodeProtocol(Protocol):
    @abstractmethod
    def supports(self, step: CodeStep) -> bool: ...

    @abstractmethod
    async def run(self, step: CodeStep, invocation: WorkflowInvocation) -> WorkflowResult | None: ...
