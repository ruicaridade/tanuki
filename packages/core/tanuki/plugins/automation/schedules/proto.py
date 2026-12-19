from abc import abstractmethod
from datetime import datetime
from typing import Protocol
from uuid import UUID

from tanuki.lib.hooks import Schedule
from tanuki.models.bot import Bot
from tanuki.plugins.automation.schedules.schema import ScheduleCreate, ScheduleDetail, ScheduleRunDetail
from tanuki.schema.subscription import SubscriptionOrigin


class WorkflowScheduleProtocol(Protocol):
    @abstractmethod
    async def create(
        self,
        bot: Bot,
        draft: ScheduleCreate,
        actor_id: str,
        user_id: UUID | None,
        origin: SubscriptionOrigin = SubscriptionOrigin.USER,
    ) -> ScheduleDetail: ...

    @abstractmethod
    async def run_now(self, bot: Bot, subscription_id: UUID) -> ScheduleRunDetail: ...

    @abstractmethod
    async def can_run(self, bot: Bot, subscription_id: UUID) -> bool: ...

    @abstractmethod
    async def list_schedules(self, bot_id: UUID | None = None) -> list[Schedule]: ...

    @abstractmethod
    async def start(self, bot_id: UUID, subscription_id: UUID) -> None: ...

    @abstractmethod
    async def wake(self, subscription_id: UUID, at: datetime) -> None: ...

    @abstractmethod
    async def sync_bot(self, bot_id: UUID) -> None: ...

    @abstractmethod
    async def fire(self, name: str, at: datetime) -> None: ...
