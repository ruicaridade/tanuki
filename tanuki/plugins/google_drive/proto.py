from abc import abstractmethod
from typing import Protocol
from uuid import UUID

from pydantic_ai.workspaces import WorkspaceBackend

from tanuki.models.bot import Bot
from tanuki.plugins.google_drive.events import GoogleDriveChange, GoogleDriveNotificationReceived
from tanuki.plugins.google_drive.schema import (
    GoogleDocCreate,
    GoogleDriveCommentCreate,
    GoogleDriveCommentDetail,
    GoogleDriveCommentPage,
    GoogleDriveCommentsRead,
    GoogleDriveFileDetail,
    GoogleDriveFileDownload,
    GoogleDriveFileDownloadDetail,
    GoogleDriveFileListItem,
    GoogleDriveFileRead,
    GoogleDriveFileUpdate,
    GoogleDriveFileUpload,
    GoogleDriveSearch,
    GoogleDriveSearchDetail,
    GoogleDriveWatchListItem,
    GoogleSharedDriveListItem,
    WordEdit,
    WordEditDetail,
)
from tanuki.schema.subscription import SubscriptionFilter
from tanuki.schema.turn import TurnInput


class GoogleDriveReadProtocol(Protocol):
    @abstractmethod
    async def edit_word(
        self, edit: WordEdit, workspace: WorkspaceBackend | None, author: str
    ) -> WordEditDetail: ...

    @abstractmethod
    async def list_drives(self) -> list[GoogleSharedDriveListItem]: ...

    @abstractmethod
    async def search(self, search: GoogleDriveSearch) -> GoogleDriveSearchDetail: ...

    @abstractmethod
    async def read(self, read: GoogleDriveFileRead) -> GoogleDriveFileDetail: ...

    @abstractmethod
    async def comments(self, read: GoogleDriveCommentsRead) -> GoogleDriveCommentPage: ...

    @abstractmethod
    async def download(
        self, download: GoogleDriveFileDownload, workspace: WorkspaceBackend | None
    ) -> GoogleDriveFileDownloadDetail: ...


class GoogleDriveWriteProtocol(Protocol):
    @abstractmethod
    async def upload(
        self, upload: GoogleDriveFileUpload, workspace: WorkspaceBackend | None
    ) -> GoogleDriveFileListItem: ...

    @abstractmethod
    async def update(
        self, update: GoogleDriveFileUpdate, workspace: WorkspaceBackend | None
    ) -> GoogleDriveFileListItem: ...

    @abstractmethod
    async def create_document(self, create: GoogleDocCreate) -> GoogleDriveFileListItem: ...

    @abstractmethod
    async def add_comment(self, comment: GoogleDriveCommentCreate) -> GoogleDriveCommentDetail: ...


class GoogleDriveWatchProtocol(Protocol):
    @abstractmethod
    async def status(self, bot: Bot) -> list[GoogleDriveWatchListItem]: ...

    @abstractmethod
    async def check(self, bot: Bot, event_filter: SubscriptionFilter, event_type: str) -> str | None: ...

    @abstractmethod
    async def synchronize(self, connection_id: UUID) -> None: ...

    @abstractmethod
    async def dispatch(self, notification: GoogleDriveNotificationReceived) -> None: ...

    @abstractmethod
    async def compose(self, bot: Bot, event: GoogleDriveChange) -> TurnInput | None: ...
