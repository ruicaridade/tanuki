from abc import abstractmethod
from typing import Protocol
from uuid import UUID

from tanuki.models.bot import Bot
from tanuki.models.user import User
from tanuki.plugins.dashboard.schema import (
    ChatMessageCreate,
    EventListItem,
    NotificationListItem,
    ThreadDetail,
    ThreadListItem,
    ThreadPatch,
    TurnListItem,
    UsageDetail,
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
    async def discard(self, bot: Bot, user: User, draft_id: UUID) -> None: ...

    @abstractmethod
    async def save(self, bot: Bot, user: User, draft: WorkflowCreate) -> WorkflowDetail: ...

    @abstractmethod
    async def usage(self, user: User, bot_id: UUID | None, days: int) -> UsageDetail: ...

    @abstractmethod
    async def turns(
        self, user: User, bot_id: UUID | None, before: UUID | None, days: int | None = None
    ) -> list[TurnListItem]: ...

    @abstractmethod
    async def notifications(self, user: User) -> list[NotificationListItem]: ...

    @abstractmethod
    async def events(self, user: User, bot_id: UUID | None, before: UUID | None) -> list[EventListItem]: ...


class ChatProtocol(Protocol):
    @abstractmethod
    async def threads(
        self, user: User, archived: bool, before: UUID | None, search: str
    ) -> list[ThreadListItem]: ...

    @abstractmethod
    async def history(self, user: User, bot: Bot, thread_id: UUID, before: UUID | None) -> ThreadDetail: ...

    @abstractmethod
    async def send(self, user: User, bot: Bot, message: ChatMessageCreate) -> ThreadListItem: ...

    @abstractmethod
    async def patch(self, user: User, bot: Bot, thread_id: UUID, changes: ThreadPatch) -> ThreadListItem: ...
