from abc import abstractmethod
from typing import TYPE_CHECKING, Protocol, runtime_checkable
from uuid import UUID

from pydantic_ai.toolsets import AbstractToolset
from pydantic_ai.workspaces import WorkspaceBackend
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.models import BotModel
from tanuki.models.bot import Bot
from tanuki.models.subscription import Subscription
from tanuki.schema.bot import BotCreate, BotMessageCreate, BotMessageDetail, BotPatch, BotProfilePatch
from tanuki.schema.browser import BrowserPage
from tanuki.schema.events.base import Event
from tanuki.schema.invocation import InvocationPlan
from tanuki.schema.subscription import SubscriptionCreate, SubscriptionTypeListItem
from tanuki.schema.tool import ToolImage
from tanuki.schema.turn import TurnReply

if TYPE_CHECKING:
    from tanuki.lib.plugin import HookContext, Observer
    from tanuki.tools.base import ToolContext


class ModelCatalogProtocol(Protocol):
    @abstractmethod
    def model(self, bot: Bot) -> BotModel: ...


class SandboxProtocol(Protocol):
    @abstractmethod
    async def attach(self, workspace_id: str | None) -> WorkspaceBackend: ...

    @abstractmethod
    def workspace_id(self, backend: WorkspaceBackend) -> str | None: ...

    @abstractmethod
    def facts(self) -> list[str]: ...


class BrowserSessionProtocol(Protocol):
    @abstractmethod
    def browser_id(self) -> str | None: ...

    @abstractmethod
    async def navigate(self, url: str) -> BrowserPage: ...

    @abstractmethod
    async def read(self) -> BrowserPage: ...

    @abstractmethod
    async def click(self, ref: str) -> BrowserPage: ...

    @abstractmethod
    async def type(self, ref: str, text: str, submit: bool) -> BrowserPage: ...

    @abstractmethod
    async def press(self, key: str) -> BrowserPage: ...

    @abstractmethod
    async def back(self) -> BrowserPage: ...

    @abstractmethod
    async def screenshot(self) -> ToolImage: ...

    @abstractmethod
    async def close(self) -> None: ...


class BrowserProtocol(Protocol):
    @abstractmethod
    def attach(self, browser_id: str | None) -> BrowserSessionProtocol: ...

    @abstractmethod
    def facts(self) -> list[str]: ...


class EventMatchProtocol(Protocol):
    @abstractmethod
    async def match(self, db: AsyncSession, event: Event) -> list[InvocationPlan]: ...


class BotRegistryProtocol(Protocol):
    @abstractmethod
    async def list_bots(self) -> list[Bot]: ...

    @abstractmethod
    async def get_bot(self, name: str) -> Bot: ...

    @abstractmethod
    async def find_bot(self, bot_id: UUID) -> Bot | None: ...

    @abstractmethod
    async def create_bot(self, draft: BotCreate) -> Bot: ...

    @abstractmethod
    async def update_bot(self, bot: Bot, changes: BotPatch) -> Bot: ...

    @abstractmethod
    async def update_profile(self, bot: Bot, profile: BotProfilePatch) -> Bot: ...

    @abstractmethod
    async def delete_bot(self, bot: Bot) -> None: ...


class BotSyncProtocol(Protocol):
    @abstractmethod
    async def sync_builtins(self) -> None: ...


class BotToolProtocol(Protocol):
    @abstractmethod
    def toolset(self, context: ToolContext) -> AbstractToolset[None]: ...


class BotConversationProtocol(Protocol):
    @abstractmethod
    async def send_message(self, bot: Bot, message: BotMessageCreate) -> BotMessageDetail: ...


class BotTurnProtocol(Protocol):
    @abstractmethod
    async def take_turn(self, context: ToolContext, system_context: str, text: str) -> TurnReply: ...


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
