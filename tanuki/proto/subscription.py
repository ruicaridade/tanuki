from abc import abstractmethod
from typing import Protocol, runtime_checkable
from uuid import UUID

from tanuki.lib.plugin import HookContext, Observer
from tanuki.models.bot import Bot
from tanuki.models.subscription import Subscription
from tanuki.schema.events.base import Event
from tanuki.schema.subscription import SubscriptionCreate, SubscriptionTypeListItem


class SubscriptionCatalogProtocol(Protocol):
    @abstractmethod
    def observer(self, event_type: str) -> Observer | None: ...

    @abstractmethod
    def owner(self, event_type: str) -> str | None: ...

    @abstractmethod
    def subscribable_types(self) -> list[SubscriptionTypeListItem]: ...


class SubscriptionManageProtocol(Protocol):
    @abstractmethod
    async def subscribe(self, bot: Bot, draft: SubscriptionCreate, created_by: str) -> Subscription: ...

    @abstractmethod
    async def ensure_subscription(self, bot: Bot, draft: SubscriptionCreate, created_by: str) -> None: ...

    @abstractmethod
    async def list_subscriptions(self, bot: Bot) -> list[Subscription]: ...

    @abstractmethod
    async def unsubscribe(self, bot: Bot, subscription_id: UUID) -> None: ...

    @abstractmethod
    async def connected_plugins(self, bot: Bot) -> frozenset[str]: ...


@runtime_checkable
class SubscriptionRunProtocol(Protocol):
    @abstractmethod
    async def request_turn(self, subscription_id: UUID, event: Event, context: HookContext) -> None: ...
