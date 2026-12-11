from abc import abstractmethod
from collections.abc import Sequence
from typing import TYPE_CHECKING, Protocol
from uuid import UUID

from pydantic_ai.workspaces import WorkspaceBackend
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.steering import Steer
from tanuki.models.access import BotGrant
from tanuki.models.bot import Bot
from tanuki.models.skill import BotSkill, BotSkillFile
from tanuki.models.subscription import Subscription
from tanuki.models.user import User
from tanuki.schema.access import BotAccessLevel, BotGrantListItem
from tanuki.schema.bot import BotCreate, BotMessageCreate, BotMessageDetail, BotPatch, BotProfilePatch
from tanuki.schema.connection import (
    BotConnectionDetail,
    BotConnectionUpdate,
    ConnectionCreate,
    ConnectionDetail,
    ConnectionListItem,
    ConnectionPatch,
    ConnectionTypeListItem,
    UnsealedConnection,
)
from tanuki.schema.events.base import Event
from tanuki.schema.reaction import Reaction
from tanuki.schema.skill import BotSkillFileExportDetail
from tanuki.schema.subscription import SubscriptionCreate, SubscriptionTypeListItem
from tanuki.schema.turn import TurnReply

if TYPE_CHECKING:
    from tanuki.lib.plugin import Observer
    from tanuki.tools.base import ToolContext


class WorkspaceProtocol(Protocol):
    @abstractmethod
    async def attach(self, workspace_id: str | None) -> WorkspaceBackend: ...

    @abstractmethod
    def workspace_id(self, backend: WorkspaceBackend) -> str | None: ...

    @abstractmethod
    def facts(self) -> list[str]: ...


class EventMatchProtocol(Protocol):
    @abstractmethod
    async def match(self, db: AsyncSession, event: Event) -> list[Reaction]: ...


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


class BotAccessProtocol(Protocol):
    @abstractmethod
    async def level(self, bot: Bot, user_id: UUID | None) -> BotAccessLevel | None: ...

    @abstractmethod
    async def allows(self, bot: Bot, user_id: UUID | None, level: BotAccessLevel) -> bool: ...

    @abstractmethod
    async def require(self, bot: Bot, user_id: UUID | None, level: BotAccessLevel) -> None: ...

    @abstractmethod
    async def owner_emails(self, bot: Bot) -> list[str]: ...

    @abstractmethod
    async def accessible(self, bots: Sequence[Bot], user_id: UUID | None) -> list[Bot]: ...

    @abstractmethod
    async def list_grants(self, bot: Bot) -> list[BotGrantListItem]: ...

    @abstractmethod
    async def grant(
        self, bot: Bot, email: str, level: BotAccessLevel, granted_by: UUID | None
    ) -> BotGrant: ...

    @abstractmethod
    async def grant_owner(self, bot: Bot, user_id: UUID) -> None: ...

    @abstractmethod
    async def revoke(self, bot: Bot, email: str, revoked_by: UUID | None) -> None: ...


class BotSyncProtocol(Protocol):
    @abstractmethod
    async def sync_builtins(self) -> None: ...


class BotSkillProtocol(Protocol):
    @abstractmethod
    async def list_skills(self, bot: Bot) -> list[BotSkill]: ...

    @abstractmethod
    async def get_skill(self, bot: Bot, name: str) -> BotSkill: ...

    @abstractmethod
    async def read_file(self, bot: Bot, name: str, path: str) -> BotSkillFile: ...

    @abstractmethod
    async def write_file(
        self, bot: Bot, name: str, path: str, content: bytes, user_id: UUID | None
    ) -> BotSkill: ...

    @abstractmethod
    async def import_file(
        self,
        *,
        bot: Bot,
        name: str,
        path: str,
        workspace: WorkspaceBackend,
        source: str,
        user_id: UUID | None,
    ) -> BotSkill: ...

    @abstractmethod
    async def export_file(
        self, *, bot: Bot, name: str, path: str, workspace: WorkspaceBackend, destination: str | None
    ) -> BotSkillFileExportDetail: ...

    @abstractmethod
    async def delete_file(self, bot: Bot, name: str, path: str, user_id: UUID | None) -> BotSkill: ...

    @abstractmethod
    async def replace_skill(self, bot: Bot, name: str, archive: bytes, user_id: UUID | None) -> BotSkill: ...

    @abstractmethod
    async def delete_skill(self, bot: Bot, name: str, user_id: UUID | None) -> None: ...

    @abstractmethod
    async def workspace(self, bot: Bot) -> WorkspaceBackend | None: ...


class BotConversationProtocol(Protocol):
    @abstractmethod
    async def send_message(self, bot: Bot, message: BotMessageCreate, user: User) -> BotMessageDetail: ...

    @abstractmethod
    async def read_message(self, bot: Bot, message_id: UUID, user: User) -> BotMessageDetail: ...


class BotTurnProtocol(Protocol):
    @abstractmethod
    async def take_turn(
        self, context: ToolContext, system_context: str | None, text: str, steer: Steer
    ) -> TurnReply: ...


class SubscriptionCatalogProtocol(Protocol):
    @abstractmethod
    def observer(self, event_type: str) -> Observer | None: ...

    @abstractmethod
    def owner(self, event_type: str) -> str | None: ...

    @abstractmethod
    def subscribable_types(self) -> list[SubscriptionTypeListItem]: ...


class SubscriptionManageProtocol(Protocol):
    @abstractmethod
    async def subscribe(
        self, bot: Bot, draft: SubscriptionCreate, created_by: str, created_by_user_id: UUID | None
    ) -> Subscription: ...

    @abstractmethod
    async def ensure_subscription(
        self, bot: Bot, draft: SubscriptionCreate, created_by: str, created_by_user_id: UUID | None
    ) -> None: ...

    @abstractmethod
    async def list_subscriptions(self, bot: Bot) -> list[Subscription]: ...

    @abstractmethod
    async def unsubscribe(
        self, bot: Bot, subscription_id: UUID, deleted_by: str, deleted_by_user_id: UUID | None
    ) -> None: ...

    @abstractmethod
    async def connected_plugins(self, bot: Bot) -> frozenset[str]: ...


class ConnectionManageProtocol(Protocol):
    @abstractmethod
    async def is_admin(self, user_id: UUID | None) -> bool: ...

    @abstractmethod
    async def require_admin(self, user_id: UUID | None) -> None: ...

    @abstractmethod
    def list_types(self) -> list[ConnectionTypeListItem]: ...

    @abstractmethod
    async def list_connections(self) -> list[ConnectionListItem]: ...

    @abstractmethod
    async def read_connection(self, plugin: str, name: str) -> ConnectionDetail: ...

    @abstractmethod
    async def create_connection(
        self, draft: ConnectionCreate, created_by: UUID | None
    ) -> ConnectionDetail: ...

    @abstractmethod
    async def update_connection(
        self, plugin: str, name: str, changes: ConnectionPatch, updated_by: UUID | None
    ) -> ConnectionDetail: ...

    @abstractmethod
    async def delete_connection(self, plugin: str, name: str, deleted_by: UUID | None) -> None: ...

    @abstractmethod
    async def list_bot_connections(self, bot: Bot) -> list[BotConnectionDetail]: ...

    @abstractmethod
    async def assign(
        self, bot: Bot, plugin: str, request: BotConnectionUpdate, assigned_by: UUID | None
    ) -> BotConnectionDetail: ...

    @abstractmethod
    async def connect(
        self, bot: Bot, plugin: str, request: BotConnectionUpdate, assigned_by: UUID | None
    ) -> BotConnectionDetail: ...

    @abstractmethod
    async def unassign(self, bot: Bot, plugin: str, unassigned_by: UUID | None) -> None: ...


class ConnectionResolverProtocol(Protocol):
    @abstractmethod
    async def unsealed(self, bot: Bot) -> dict[str, UnsealedConnection]: ...
