from collections.abc import Sequence
from datetime import UTC, datetime

from tanuki.plugins.google_drive.api import GoogleApiFile
from tanuki.plugins.google_drive.client import GoogleDriveClient
from tanuki.plugins.google_drive.errors import (
    GoogleDriveDriveNotAllowedError,
    GoogleDriveFileTooLargeError,
    GoogleDriveFileUnavailableError,
    GoogleDriveFolderReadError,
    GoogleDriveNotFolderError,
    GoogleDriveRequestError,
    GoogleDriveUnreadableError,
)
from tanuki.plugins.google_drive.schema import (
    GoogleDocCreate,
    GoogleDriveCommentCreate,
    GoogleDriveCommentDetail,
    GoogleDriveFileDetail,
    GoogleDriveFileKind,
    GoogleDriveFileListItem,
    GoogleDriveFileRead,
    GoogleDriveSearch,
    GoogleSharedDriveListItem,
)

FOLDER_TYPE = "application/vnd.google-apps.folder"
SHORTCUT_TYPE = "application/vnd.google-apps.shortcut"
DOCUMENT_TYPE = "application/vnd.google-apps.document"
SPREADSHEET_TYPE = "application/vnd.google-apps.spreadsheet"
PRESENTATION_TYPE = "application/vnd.google-apps.presentation"
KIND_TYPES = {
    GoogleDriveFileKind.DOCUMENT: DOCUMENT_TYPE,
    GoogleDriveFileKind.SPREADSHEET: SPREADSHEET_TYPE,
    GoogleDriveFileKind.PRESENTATION: PRESENTATION_TYPE,
    GoogleDriveFileKind.FOLDER: FOLDER_TYPE,
    GoogleDriveFileKind.PDF: "application/pdf",
}
EXPORTS = {
    DOCUMENT_TYPE: "text/markdown",
    SPREADSHEET_TYPE: "text/csv",
    PRESENTATION_TYPE: "text/plain",
}
TEXT_TYPES = frozenset(
    {
        "application/json",
        "application/xml",
        "application/yaml",
        "application/x-yaml",
        "application/javascript",
        "application/sql",
    }
)
RECENT_FIRST = "modifiedTime desc"
READ_LIMIT = 40000
DOWNLOAD_LIMIT = 5_000_000
NOT_FOUND = 404
EARLIEST = datetime.min.replace(tzinfo=UTC)


class GoogleDriveService:
    def __init__(self, client: GoogleDriveClient, drives: Sequence[str]) -> None:
        self.client = client
        self.allowed = frozenset(drives)

    async def list_drives(self) -> list[GoogleSharedDriveListItem]:
        return [
            GoogleSharedDriveListItem(id=drive.id, name=drive.name)
            for drive in await self.client.list_drives()
            if self._visible(drive=drive.id)
        ]

    async def search(self, search: GoogleDriveSearch) -> list[GoogleDriveFileListItem]:
        clauses = ["trashed = false"]
        drives: list[str | None] = [*sorted(self.allowed)] if self.allowed else [None]

        if search.drive is not None:
            self._require(drive=search.drive)
            drives = [search.drive]

        if search.text is not None:
            clauses.append(f"fullText contains {_literal(value=search.text)}")

        if search.name is not None:
            clauses.append(f"name contains {_literal(value=search.name)}")

        if search.kind is not None:
            clauses.append(f"mimeType = {_literal(value=KIND_TYPES[search.kind])}")

        if search.folder is not None:
            folder = await self._folder(folder_id=search.folder)
            clauses.append(f"{_literal(value=folder.id)} in parents")
            drives = [folder.drive_id]

        order_by = None if search.text is not None else RECENT_FIRST
        found: list[GoogleApiFile] = []

        for drive in drives:
            found.extend(
                await self.client.list_files(
                    query=" and ".join(clauses), drive=drive, order_by=order_by, limit=search.limit
                )
            )

        visible = [file for file in found if self._visible(drive=file.drive_id)]

        if len(drives) > 1 and order_by is not None:
            visible.sort(key=lambda file: file.modified_time or EARLIEST, reverse=True)

        return [_item(file=file) for file in visible[: search.limit]]

    async def read(self, read: GoogleDriveFileRead) -> GoogleDriveFileDetail:
        file = await self._resolved(file_id=read.file)
        export = EXPORTS.get(file.mime_type)

        if file.mime_type == FOLDER_TYPE:
            raise GoogleDriveFolderReadError(name=file.name)

        if export is not None:
            data = await self.client.export(file_id=file.id, mime_type=export)
            text_format = export
        elif _textual(mime_type=file.mime_type):
            if file.size is not None and file.size > DOWNLOAD_LIMIT:
                raise GoogleDriveFileTooLargeError(name=file.name, size=file.size, limit=DOWNLOAD_LIMIT)

            data = await self.client.download(file_id=file.id)
            text_format = file.mime_type
        else:
            raise GoogleDriveUnreadableError(name=file.name, mime_type=file.mime_type)

        text = data.decode(errors="replace")
        end = read.offset + READ_LIMIT

        return GoogleDriveFileDetail(
            file=_item(file=file),
            format=text_format,
            content=text[read.offset : end],
            offset=read.offset,
            next_offset=end if end < len(text) else None,
            length=len(text),
        )

    async def create_document(self, create: GoogleDocCreate) -> GoogleDriveFileListItem:
        folder = await self._folder(folder_id=create.folder)
        created = await self.client.create_document(
            name=create.name, folder=folder.id, markdown=create.markdown
        )
        return _item(file=created)

    async def add_comment(self, comment: GoogleDriveCommentCreate) -> GoogleDriveCommentDetail:
        file = await self._resolved(file_id=comment.file)
        created = await self.client.create_comment(file_id=file.id, text=comment.text)
        return GoogleDriveCommentDetail(id=created.id, file=_item(file=file))

    async def _folder(self, folder_id: str) -> GoogleApiFile:
        folder = await self._resolved(file_id=folder_id)

        if folder.mime_type != FOLDER_TYPE:
            raise GoogleDriveNotFolderError(name=folder.name)

        return folder

    async def _resolved(self, file_id: str) -> GoogleApiFile:
        file = await self._file(file_id=file_id)

        if file.mime_type == SHORTCUT_TYPE and file.shortcut_details is not None:
            return await self._file(file_id=file.shortcut_details.target_id)

        return file

    async def _file(self, file_id: str) -> GoogleApiFile:
        try:
            file = await self.client.get_file(file_id=file_id)
        except GoogleDriveRequestError as error:
            if error.status_code != NOT_FOUND:
                raise

            raise GoogleDriveFileUnavailableError(file=file_id) from error

        if not self._visible(drive=file.drive_id):
            raise GoogleDriveFileUnavailableError(file=file_id)

        return file

    def _require(self, drive: str) -> None:
        if not self._visible(drive=drive):
            raise GoogleDriveDriveNotAllowedError(drive=drive)

    def _visible(self, drive: str | None) -> bool:
        return not self.allowed or drive in self.allowed


def _textual(mime_type: str) -> bool:
    return mime_type.startswith("text/") or mime_type in TEXT_TYPES


def _literal(value: str) -> str:
    escaped = value.replace("\\", "\\\\").replace("'", "\\'")
    return f"'{escaped}'"


def _item(file: GoogleApiFile) -> GoogleDriveFileListItem:
    return GoogleDriveFileListItem(
        id=file.id,
        name=file.name,
        mime_type=file.mime_type,
        modified_at=file.modified_time,
        url=file.web_view_link,
        drive=file.drive_id,
        folder=file.parents[0] if file.parents else None,
    )
