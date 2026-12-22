from abc import abstractmethod
from typing import Protocol
from uuid import UUID

from tanuki.models.bot import Bot
from tanuki.plugins.integrations.slack.events import (
    SlackAppRequested,
    SlackAvatarPreviewRequested,
    SlackMessageReceived,
    SlackReply,
)
from tanuki.plugins.integrations.slack.models import SlackWorkspace
from tanuki.plugins.integrations.slack.schema import (
    SlackAppDetail,
    SlackEnvelope,
    SlackEventCallback,
    SlackFileCreate,
    SlackFileSharedDetail,
    SlackUnsavedFile,
    SlackWorkspaceCreate,
)
from tanuki.proto import WorkspaceFiles
from tanuki.schema.access import TurnInitiator
from tanuki.schema.avatar import BotAvatar
from tanuki.schema.events.base import Event
from tanuki.schema.subscription import SubscriptionCreate, SubscriptionFilter
from tanuki.schema.turn import TurnInput


class SlackWorkspaceProtocol(Protocol):
    @abstractmethod
    async def grant_workspace(self, grant: SlackWorkspaceCreate) -> SlackWorkspace: ...

    @abstractmethod
    async def list_workspaces(self) -> list[SlackWorkspace]: ...

    @abstractmethod
    async def get_workspace(self, team_id: str) -> SlackWorkspace: ...

    @abstractmethod
    async def request_removal(self, team_id: str) -> None: ...

    @abstractmethod
    async def remove_workspace(self, team_id: str) -> None: ...


class SlackAppProtocol(Protocol):
    @abstractmethod
    async def list_apps(self, bot: Bot) -> list[SlackAppDetail]: ...

    @abstractmethod
    async def connect_app(self, bot: Bot, team_id: str, reply: SlackReply | None) -> SlackAppDetail: ...

    @abstractmethod
    async def choose_team(self, team_id: str | None, origin: Event | None) -> str: ...

    @abstractmethod
    async def install_app(self, state: str, code: str | None, error: str | None) -> str: ...

    @abstractmethod
    async def plan_preview(
        self, bot: Bot, avatar: BotAvatar, title: str, origin: Event | None
    ) -> SlackAvatarPreviewRequested: ...


class SlackAppSyncProtocol(Protocol):
    @abstractmethod
    async def sync_apps(self) -> None: ...

    @abstractmethod
    async def update_bot_apps(self, bot_id: UUID) -> None: ...

    @abstractmethod
    async def delete_bot_apps(self, bot_id: UUID) -> None: ...

    @abstractmethod
    async def subscribe_defaults(self, bot_id: UUID, team_id: str, bot_user_id: str) -> None: ...

    @abstractmethod
    async def update_bot_icons(self, bot_id: UUID, avatar: BotAvatar) -> None: ...

    @abstractmethod
    async def forget_installation(self, app_id: str) -> None: ...

    @abstractmethod
    async def create_requested_app(self, request: SlackAppRequested) -> None: ...

    @abstractmethod
    async def post_preview(self, request: SlackAvatarPreviewRequested) -> None: ...


class SlackIntakeProtocol(Protocol):
    @abstractmethod
    async def verify_event(
        self, body: bytes, timestamp: str | None, signature: str | None
    ) -> SlackEnvelope: ...

    @abstractmethod
    async def read_callback(self, callback: SlackEventCallback) -> Event | None: ...

    @abstractmethod
    async def compose_turn(self, message: SlackMessageReceived, bot: Bot) -> TurnInput: ...

    @abstractmethod
    async def save_attachments(
        self, bot: Bot, message: SlackMessageReceived, workspace: WorkspaceFiles | None
    ) -> list[SlackUnsavedFile]: ...

    @abstractmethod
    async def find_initiator(self, message: SlackMessageReceived) -> TurnInitiator | None: ...

    @abstractmethod
    async def check_observation(self, bot: Bot, event_filter: SubscriptionFilter) -> str | None: ...

    @abstractmethod
    def default_subscriptions(self, team_id: str, bot_user_id: str) -> list[SubscriptionCreate]: ...


class SlackMessengerProtocol(Protocol):
    @abstractmethod
    async def post_message(
        self,
        *,
        bot_id: UUID,
        team_id: str,
        channel_id: str,
        thread_ts: str | None,
        text: str,
        initiator_user_id: UUID | None = None,
        reply_to_request_id: UUID | None = None,
    ) -> None: ...

    @abstractmethod
    async def post_ephemeral(
        self,
        *,
        bot_id: UUID,
        team_id: str,
        channel_id: str,
        user_id: str,
        thread_ts: str | None,
        text: str,
    ) -> None: ...

    @abstractmethod
    async def show_typing(self, bot_id: UUID, team_id: str, channel_id: str, thread_ts: str) -> bool: ...

    @abstractmethod
    async def clear_typing(self, bot_id: UUID, team_id: str, channel_id: str, thread_ts: str) -> None: ...

    @abstractmethod
    async def add_reaction(self, bot_id: UUID, team_id: str, channel_id: str, ts: str, name: str) -> None: ...

    @abstractmethod
    async def share_file(
        self, bot: Bot, origin: Event | None, workspace: WorkspaceFiles | None, upload: SlackFileCreate
    ) -> SlackFileSharedDetail: ...


class SlackManagementProtocol(SlackWorkspaceProtocol, SlackAppProtocol, Protocol):
    pass
