from abc import abstractmethod
from typing import Protocol

from tanuki.lib.plugin import ResourceFact
from tanuki.plugins.integrations.google_drive.schema import (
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
    GoogleSharedDriveListItem,
    WordEdit,
    WordEditDetail,
)
from tanuki.proto import WorkspaceFiles


class GoogleDriveReadProtocol(Protocol):
    @abstractmethod
    async def edit_word(
        self, edit: WordEdit, workspace: WorkspaceFiles | None, author: str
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
        self, download: GoogleDriveFileDownload, workspace: WorkspaceFiles | None
    ) -> GoogleDriveFileDownloadDetail: ...


class GoogleDriveWriteProtocol(Protocol):
    @abstractmethod
    async def location(self, reference: str) -> ResourceFact: ...

    @abstractmethod
    async def upload(
        self, upload: GoogleDriveFileUpload, workspace: WorkspaceFiles | None
    ) -> GoogleDriveFileListItem: ...

    @abstractmethod
    async def update(
        self, update: GoogleDriveFileUpdate, workspace: WorkspaceFiles | None
    ) -> GoogleDriveFileListItem: ...

    @abstractmethod
    async def create_document(self, create: GoogleDocCreate) -> GoogleDriveFileListItem: ...

    @abstractmethod
    async def add_comment(self, comment: GoogleDriveCommentCreate) -> GoogleDriveCommentDetail: ...
