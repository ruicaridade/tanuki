from abc import abstractmethod
from typing import Protocol
from uuid import UUID

from tanuki.models.bot import Bot
from tanuki.plugins.integrations.slack.events import (
    SlackAppRequested,
    SlackAvatarPreviewRequested,
    SlackMessageReceived,
    SlackMessageRequested,
    SlackReply,
)
from tanuki.plugins.integrations.slack.models import SlackWorkspace
from tanuki.plugins.integrations.slack.schema import (
    SlackAppCreation,
    SlackAppDetail,
    SlackEnvelope,
    SlackEventCallback,
    SlackFile,
    SlackFileCreate,
    SlackFileSharedDetail,
    SlackInstallation,
    SlackManifest,
    SlackManifestUpdate,
    SlackMemberDetail,
    SlackMessageCreate,
    SlackThreadMessage,
    SlackTokenRotation,
    SlackUnsavedFile,
    SlackUploadedFile,
    SlackWorkspaceCreate,
)
from tanuki.proto import WorkspaceFiles
from tanuki.schema.access import TurnInitiator
from tanuki.schema.avatar import BotAvatar
from tanuki.schema.events.base import Event
from tanuki.schema.subscription import SubscriptionCreate, SubscriptionFilter
from tanuki.schema.turn import TurnInput


class SlackApiProtocol(Protocol):
    @abstractmethod
    async def rotate_token(self, refresh_token: str) -> SlackTokenRotation: ...

    @abstractmethod
    async def create_app(self, token: str, manifest: SlackManifest) -> SlackAppCreation: ...

    @abstractmethod
    async def update_app(self, token: str, app_id: str, manifest: SlackManifest) -> SlackManifestUpdate: ...

    @abstractmethod
    async def delete_app(self, token: str, app_id: str) -> None: ...

    @abstractmethod
    async def exchange_code(
        self, client_id: str, client_secret: str, code: str, redirect_uri: str
    ) -> SlackInstallation: ...

    @abstractmethod
    async def post_message(self, token: str, channel: str, thread_ts: str | None, text: str) -> str: ...

    @abstractmethod
    async def post_ephemeral(
        self, token: str, channel: str, user: str, thread_ts: str | None, text: str
    ) -> None: ...

    @abstractmethod
    async def read_member(self, token: str, user_id: str) -> SlackMemberDetail: ...

    @abstractmethod
    async def set_icon(self, token: str, app_id: str, image: bytes) -> None: ...

    @abstractmethod
    async def upload_file(
        self,
        *,
        token: str,
        channel: str,
        thread_ts: str | None,
        content: bytes,
        filename: str,
        title: str,
        comment: str | None = None,
        alt_text: str | None = None,
    ) -> SlackUploadedFile: ...

    @abstractmethod
    async def download_file(self, token: str, url: str, limit: int) -> bytes: ...

    @abstractmethod
    async def read_file_info(self, token: str, file_id: str) -> SlackFile: ...

    @abstractmethod
    async def set_status(self, token: str, channel: str, thread_ts: str, status: str) -> None: ...

    @abstractmethod
    async def add_reaction(self, token: str, channel: str, ts: str, name: str) -> None: ...

    @abstractmethod
    async def read_history(self, token: str, channel: str) -> None: ...

    @abstractmethod
    async def list_replies(
        self, token: str, channel: str, ts: str, oldest: str | None, latest: str
    ) -> list[SlackThreadMessage]: ...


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

    @abstractmethod
    async def plan_message(
        self,
        bot: Bot,
        draft: SlackMessageCreate,
        origin: Event | None,
        initiator_user_id: UUID | None,
    ) -> SlackMessageRequested: ...


class SlackManagementProtocol(SlackWorkspaceProtocol, SlackAppProtocol, Protocol):
    pass
