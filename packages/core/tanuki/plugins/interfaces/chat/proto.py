from abc import abstractmethod
from typing import Protocol
from uuid import UUID

from tanuki.models.bot import Bot
from tanuki.models.user import User
from tanuki.plugins.interfaces.chat.schema import (
    ChatMessageCreate,
    ThreadDetail,
    ThreadListItem,
    ThreadPatch,
)


class ChatProtocol(Protocol):
    @abstractmethod
    async def settled_count(self, user: User) -> int: ...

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
