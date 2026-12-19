from abc import abstractmethod
from collections.abc import Awaitable, Mapping, Sequence
from contextlib import AbstractAsyncContextManager
from typing import TYPE_CHECKING, Protocol, runtime_checkable
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.skill_workspace import SkillLibrary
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
    BotConnectionVersion,
    ConnectionCreate,
    ConnectionDetail,
    ConnectionListItem,
    ConnectionPatch,
    ConnectionTypeListItem,
    UnsealedConnection,
)
from tanuki.schema.events.base import Conversational, Event
from tanuki.schema.events.bot import BotTurnCompleted, BotTurnRequested, TurnOutcome
from tanuki.schema.events.tanuki import HookFailed, HookFailureResolved, HookRetryRequested
from tanuki.schema.health import HealthReport
from tanuki.schema.identity import UserDetail, VerifiedIdentity
from tanuki.schema.reaction import Reaction
from tanuki.schema.skill import BotSkillFileExportDetail, SkillFileVersion, SkillGroup
from tanuki.schema.subscription import SubscriptionCreate, SubscriptionOrigin, SubscriptionTypeListItem
from tanuki.schema.turn import TurnReply

if TYPE_CHECKING:
    from tanuki.lib.checkpoints import TurnJournal
    from tanuki.lib.plugin import Observer, Plugin, PluginTurn
    from tanuki.lib.steering import Steer
    from tanuki.tools.base import ToolContext


class WorkspaceReference(Protocol):
    @property
    @abstractmethod
    def id(self) -> str: ...

    @property
    @abstractmethod
    def provider(self) -> str: ...


class WorkspaceBackend(Protocol):
    @property
    @abstractmethod
    def ref(self) -> WorkspaceReference | None: ...

    @abstractmethod
    async def working_dir(self) -> str: ...


class CommandOutput(Protocol):
    @property
    @abstractmethod
    def exit_code(self) -> int: ...

    @property
    @abstractmethod
    def stdout(self) -> str: ...

    @property
    @abstractmethod
    def stderr(self) -> str: ...


type WorkspaceCommand = str | Sequence[str]


@runtime_checkable
class SupportsCommands(WorkspaceBackend, Protocol):
    @abstractmethod
    def run(
        self,
        command: WorkspaceCommand,
        *,
        shell: bool = False,
        env: Mapping[str, str] | None = None,
        timeout: float | None = None,
    ) -> Awaitable[CommandOutput]: ...


class WorkspacePaths(Protocol):
    @property
    @abstractmethod
    def sep(self) -> str: ...

    @abstractmethod
    def normcase(self, path: str, /) -> str: ...

    @abstractmethod
    def isabs(self, path: str, /) -> bool: ...

    @abstractmethod
    def splitdrive(self, path: str, /) -> tuple[str, str]: ...

    @abstractmethod
    def join(self, path: str, /, *paths: str) -> str: ...


class WorkspaceEntry(Protocol):
    @property
    @abstractmethod
    def name(self) -> str: ...

    @property
    @abstractmethod
    def size(self) -> int | None: ...

    @property
    @abstractmethod
    def is_dir(self) -> bool: ...


class WorkspaceFiles(Protocol):
    @property
    @abstractmethod
    def paths(self) -> WorkspacePaths: ...

    @property
    @abstractmethod
    def error(self) -> type[Exception]: ...

    @abstractmethod
    async def working_dir(self) -> str: ...

    @abstractmethod
    async def resolve(self, path: str, *, base: str | None = None) -> str: ...

    @abstractmethod
    async def realpath(self, path: str) -> str: ...

    @abstractmethod
    async def stat(self, path: str) -> WorkspaceEntry: ...

    @abstractmethod
    async def read_bytes(self, path: str) -> bytes: ...

    @abstractmethod
    async def write_bytes(self, path: str, data: bytes) -> None: ...

    @abstractmethod
    async def read_text(self, path: str) -> str: ...

    @abstractmethod
    async def write_text(self, path: str, content: str) -> None: ...

    @abstractmethod
    async def exists(self, path: str) -> bool: ...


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


class IdentityProtocol(Protocol):
    @abstractmethod
    async def resolve(self, identity: VerifiedIdentity) -> User: ...

    @abstractmethod
    async def ensure_user(self, email: str) -> User: ...

    @abstractmethod
    def is_admin(self, user: User) -> bool: ...

    @abstractmethod
    def detail(self, user: User) -> UserDetail: ...


class TurnHistoryProtocol(Protocol):
    @abstractmethod
    async def find_turn_outcome(self, origin_event_id: UUID) -> TurnOutcome | None: ...

    @abstractmethod
    async def list_pending_turns(self, request: BotTurnRequested) -> list[BotTurnRequested]: ...

    @abstractmethod
    async def find_last_turn(self, bot_id: UUID, conversation_key: str) -> BotTurnCompleted | None: ...


class TurnPluginsProtocol(Protocol):
    @abstractmethod
    def open_turn(
        self, db: AsyncSession, context: ToolContext, connected: Mapping[str, UnsealedConnection]
    ) -> AbstractAsyncContextManager[tuple[list[Plugin], list[PluginTurn]]]: ...


class BotTurnProtocol(Protocol):
    @abstractmethod
    async def take_turn(
        self, context: ToolContext, system_context: str | None, text: str, steer: Steer, journal: TurnJournal
    ) -> TurnReply: ...


class HealthProtocol(Protocol):
    @abstractmethod
    async def check_liveness(self) -> HealthReport: ...

    @abstractmethod
    async def check_readiness(self) -> HealthReport: ...

    @abstractmethod
    async def check_startup(self) -> HealthReport: ...


class ReactionRecoveryProtocol(Protocol):
    @abstractmethod
    async def failures(self, before: UUID | None, limit: int) -> list[HookFailed]: ...

    @abstractmethod
    async def retry(self, failure_id: UUID, user_id: UUID) -> HookRetryRequested: ...

    @abstractmethod
    async def resolve(self, failure_id: UUID, user_id: UUID) -> HookFailureResolved: ...


class BotRegistryProtocol(Protocol):
    @abstractmethod
    async def sync_builtins(self) -> None: ...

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
    async def levels(self, bots: Sequence[Bot], user_id: UUID | None) -> Mapping[UUID, BotAccessLevel]: ...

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


class BotSkillProtocol(Protocol):
    @abstractmethod
    async def inherited(self, bot: Bot) -> list[SkillGroup]: ...

    @abstractmethod
    async def list_skills(self, bot: Bot) -> list[BotSkill]: ...

    @abstractmethod
    async def get_skill(self, bot: Bot, name: str) -> BotSkill: ...

    @abstractmethod
    async def read_file(self, bot: Bot, name: str, path: str) -> BotSkillFile: ...

    @abstractmethod
    async def write_file(
        self,
        bot: Bot,
        name: str,
        path: str,
        content: bytes,
        user_id: UUID | None,
        *,
        expected_version: SkillFileVersion | None = None,
    ) -> BotSkill: ...

    @abstractmethod
    async def import_file(
        self,
        *,
        bot: Bot,
        name: str,
        path: str,
        workspace: WorkspaceFiles,
        source: str,
        user_id: UUID | None,
    ) -> BotSkill: ...

    @abstractmethod
    async def export_file(
        self, *, bot: Bot, name: str, path: str, workspace: WorkspaceFiles, destination: str | None
    ) -> BotSkillFileExportDetail: ...

    @abstractmethod
    async def delete_file(self, bot: Bot, name: str, path: str, user_id: UUID | None) -> BotSkill: ...

    @abstractmethod
    async def replace_skill(self, bot: Bot, name: str, archive: bytes, user_id: UUID | None) -> BotSkill: ...

    @abstractmethod
    async def delete_skill(self, bot: Bot, name: str, user_id: UUID | None) -> None: ...

    @abstractmethod
    async def workspace(self, bot: Bot) -> SkillLibrary | None: ...


class BotConversationProtocol(Protocol):
    @abstractmethod
    async def send_message(self, bot: Bot, message: BotMessageCreate, user: User) -> BotMessageDetail: ...

    @abstractmethod
    async def read_message(self, bot: Bot, message_id: UUID, user: User) -> BotMessageDetail: ...


class SubscriptionMatchProtocol(Protocol):
    @abstractmethod
    async def match_event(self, db: AsyncSession, event: Conversational) -> list[Subscription]: ...


class SubscriptionCatalogProtocol(Protocol):
    @abstractmethod
    def observer(self, event_type: str) -> Observer | None: ...

    @abstractmethod
    def owner(self, event_type: str) -> str | None: ...

    @abstractmethod
    def subscribable_types(self) -> list[SubscriptionTypeListItem]: ...


class SubscriptionManageProtocol(Protocol):
    @abstractmethod
    async def create_managed_subscription(
        self,
        bot: Bot,
        draft: SubscriptionCreate,
        created_by: str,
        created_by_user_id: UUID | None,
        origin: SubscriptionOrigin = SubscriptionOrigin.USER,
    ) -> Subscription: ...

    @abstractmethod
    async def subscribe(
        self,
        bot: Bot,
        draft: SubscriptionCreate,
        created_by: str,
        created_by_user_id: UUID | None,
        origin: SubscriptionOrigin = SubscriptionOrigin.USER,
    ) -> Subscription: ...

    @abstractmethod
    async def ensure_subscription(
        self,
        bot: Bot,
        draft: SubscriptionCreate,
        created_by: str,
        created_by_user_id: UUID | None,
        origin: SubscriptionOrigin = SubscriptionOrigin.USER,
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
    async def check_connection(self, plugin: str, name: str) -> None: ...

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
    async def resolve_assignment(self, plugin: str, binding: BotConnectionVersion) -> UnsealedConnection: ...

    @abstractmethod
    async def unsealed(self, bot: Bot) -> dict[str, UnsealedConnection]: ...


class ConnectionProtocol(ConnectionManageProtocol, ConnectionResolverProtocol, Protocol):
    pass
