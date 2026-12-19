from abc import abstractmethod
from typing import Protocol
from uuid import UUID

from tanuki.models.user import User
from tanuki.plugins.interfaces.activity.schema import (
    EventListItem,
    TurnListItem,
    UsageDetail,
)


class ActivityProtocol(Protocol):
    @abstractmethod
    async def usage(self, user: User, bot_id: UUID | None, days: int) -> UsageDetail: ...

    @abstractmethod
    async def turns(
        self, user: User, bot_id: UUID | None, before: UUID | None, days: int | None = None
    ) -> list[TurnListItem]: ...

    @abstractmethod
    async def events(self, user: User, bot_id: UUID | None, before: UUID | None) -> list[EventListItem]: ...
