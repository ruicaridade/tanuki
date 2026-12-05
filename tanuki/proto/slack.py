from abc import abstractmethod
from typing import Protocol

from tanuki.models.bot import Bot
from tanuki.models.slack import SlackApp, SlackWorkspace
from tanuki.schema.slack import (
    SlackAppCreation,
    SlackAppDetail,
    SlackEnvelope,
    SlackInstallation,
    SlackManifest,
    SlackManifestUpdate,
    SlackThreadMessage,
    SlackTokenRotation,
    SlackWorkspaceCreate,
)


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
    async def add_reaction(self, token: str, channel: str, ts: str, name: str) -> None: ...

    @abstractmethod
    async def remove_reaction(self, token: str, channel: str, ts: str, name: str) -> None: ...

    @abstractmethod
    async def list_replies(
        self, token: str, channel: str, ts: str, limit: int
    ) -> list[SlackThreadMessage]: ...


class SlackWorkspaceProtocol(Protocol):
    @abstractmethod
    async def grant_workspace(self, grant: SlackWorkspaceCreate) -> SlackWorkspace: ...

    @abstractmethod
    async def list_workspaces(self) -> list[SlackWorkspace]: ...

    @abstractmethod
    async def get_workspace(self, team_id: str) -> SlackWorkspace: ...

    @abstractmethod
    async def delete_workspace(self, workspace: SlackWorkspace) -> None: ...


class SlackAppProtocol(Protocol):
    @abstractmethod
    async def list_apps(self, bot: Bot) -> list[SlackAppDetail]: ...

    @abstractmethod
    async def connect_app(self, bot: Bot, team_id: str) -> SlackAppDetail: ...

    @abstractmethod
    async def install_app(self, state: str, code: str | None, error: str | None) -> str: ...

    @abstractmethod
    async def verify_event(
        self, body: bytes, timestamp: str | None, signature: str | None
    ) -> SlackEnvelope: ...


class BotSlackProtocol(Protocol):
    @abstractmethod
    async def update_bot_apps(self, bot: Bot) -> None: ...

    @abstractmethod
    async def delete_bot_apps(self, bot: Bot) -> None: ...


class SlackSyncProtocol(Protocol):
    @abstractmethod
    async def sync_apps(self) -> None: ...


class SlackMessengerProtocol(Protocol):
    @abstractmethod
    async def post_reply(
        self, slack_app: SlackApp, channel: str, thread_ts: str | None, text: str
    ) -> str: ...

    @abstractmethod
    async def mark_working(self, slack_app: SlackApp, channel: str, ts: str) -> None: ...

    @abstractmethod
    async def clear_working(self, slack_app: SlackApp, channel: str, ts: str) -> None: ...

    @abstractmethod
    async def read_thread(
        self, slack_app: SlackApp, channel: str, thread_ts: str, before_ts: str
    ) -> list[SlackThreadMessage]: ...
