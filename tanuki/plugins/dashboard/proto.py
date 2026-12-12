from abc import abstractmethod
from typing import Protocol
from uuid import UUID

from tanuki.models.bot import Bot
from tanuki.models.user import User
from tanuki.plugins.dashboard.schema import (
    EventListItem,
    NotificationListItem,
    TurnListItem,
    WorkflowCreate,
    WorkflowDetail,
    WorkspaceDetail,
)


class DashboardProtocol(Protocol):
    @abstractmethod
    async def workspace(self, user: User) -> WorkspaceDetail: ...

    @abstractmethod
    async def workflows(self, user: User) -> list[WorkflowDetail]: ...

    @abstractmethod
    async def save(self, bot: Bot, user: User, draft: WorkflowCreate) -> WorkflowDetail: ...

    @abstractmethod
    async def turns(
        self, user: User, bot_id: UUID | None, before: UUID | None, conversation: str | None
    ) -> list[TurnListItem]: ...

    @abstractmethod
    async def notifications(self, user: User) -> list[NotificationListItem]: ...

    @abstractmethod
    async def events(self, user: User, bot_id: UUID | None, before: UUID | None) -> list[EventListItem]: ...
