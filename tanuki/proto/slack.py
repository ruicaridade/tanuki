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
    async def install_app(self, state: str, code: str | None, error: str | None) -> SlackApp: ...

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
