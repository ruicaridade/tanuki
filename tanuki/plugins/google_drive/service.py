import posixpath
import zipfile
from collections.abc import Callable, Sequence
from datetime import UTC, datetime
from functools import partial
from xml.etree.ElementTree import ParseError

import anyio.to_thread
from pydantic_ai.workspaces import WorkspaceBackend
from pypdf.errors import PyPdfError

from tanuki.plugins.google_drive.api import GoogleApiCommentDetail, GoogleApiFile
from tanuki.plugins.google_drive.client import GoogleDriveClient
from tanuki.plugins.google_drive.errors import (
    GoogleDriveDriveNotAllowedError,
    GoogleDriveFileTooLargeError,
    GoogleDriveFileUnavailableError,
    GoogleDriveFolderReadError,
    GoogleDriveFormatError,
    GoogleDriveNotFolderError,
    GoogleDriveParseError,
    GoogleDriveRequestError,
    GoogleDriveUnreadableError,
    GoogleDriveWorkspaceError,
)
from tanuki.plugins.google_drive.office import read_docx, read_pptx, read_xlsx
from tanuki.plugins.google_drive.pdf import read_pdf
from tanuki.plugins.google_drive.render import render_document, render_presentation, render_spreadsheet
from tanuki.plugins.google_drive.schema import (
    GoogleDocCreate,
    GoogleDriveComment,
    GoogleDriveCommentCreate,
    GoogleDriveCommentDetail,
    GoogleDriveCommentKind,
    GoogleDriveExtract,
    GoogleDriveFileDetail,
    GoogleDriveFileDownload,
    GoogleDriveFileDownloadDetail,
    GoogleDriveFileKind,
    GoogleDriveFileListItem,
    GoogleDriveFileRead,
    GoogleDriveFileUpdate,
    GoogleDriveFileUpload,
    GoogleDriveReply,
    GoogleDriveSearch,
    GoogleSharedDriveListItem,
)
from tanuki.plugins.google_drive.workspace import DriveWorkspace

GOOGLE_PREFIX = "application/vnd.google-apps."
FOLDER_TYPE = f"{GOOGLE_PREFIX}folder"
SHORTCUT_TYPE = f"{GOOGLE_PREFIX}shortcut"
DOCUMENT_TYPE = f"{GOOGLE_PREFIX}document"
SPREADSHEET_TYPE = f"{GOOGLE_PREFIX}spreadsheet"
PRESENTATION_TYPE = f"{GOOGLE_PREFIX}presentation"
DOCX_TYPE = "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
XLSX_TYPE = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
PPTX_TYPE = "application/vnd.openxmlformats-officedocument.presentationml.presentation"
PDF_TYPE = "application/pdf"
KIND_TYPES = {
    GoogleDriveFileKind.DOCUMENT: DOCUMENT_TYPE,
    GoogleDriveFileKind.SPREADSHEET: SPREADSHEET_TYPE,
    GoogleDriveFileKind.PRESENTATION: PRESENTATION_TYPE,
    GoogleDriveFileKind.FOLDER: FOLDER_TYPE,
    GoogleDriveFileKind.PDF: PDF_TYPE,
}
PARSERS: dict[str, Callable[[bytes], GoogleDriveExtract]] = {
    DOCX_TYPE: read_docx,
    XLSX_TYPE: read_xlsx,
    PPTX_TYPE: read_pptx,
    PDF_TYPE: read_pdf,
}
EXPORTS = {
    DOCUMENT_TYPE: (DOCX_TYPE, ".docx"),
    SPREADSHEET_TYPE: (XLSX_TYPE, ".xlsx"),
    PRESENTATION_TYPE: (PPTX_TYPE, ".pptx"),
}
CONTENT_TYPES = {
    ".docx": DOCX_TYPE,
    ".xlsx": XLSX_TYPE,
    ".pptx": PPTX_TYPE,
    ".pdf": PDF_TYPE,
    ".doc": "application/msword",
    ".xls": "application/vnd.ms-excel",
    ".ppt": "application/vnd.ms-powerpoint",
    ".odt": "application/vnd.oasis.opendocument.text",
    ".ods": "application/vnd.oasis.opendocument.spreadsheet",
    ".odp": "application/vnd.oasis.opendocument.presentation",
    ".rtf": "application/rtf",
    ".csv": "text/csv",
    ".txt": "text/plain",
    ".md": "text/markdown",
    ".html": "text/html",
    ".json": "application/json",
    ".png": "image/png",
    ".jpg": "image/jpeg",
    ".jpeg": "image/jpeg",
}
CONVERSIONS = {
    **dict.fromkeys((".docx", ".doc", ".odt", ".rtf", ".txt", ".md", ".html"), DOCUMENT_TYPE),
    **dict.fromkeys((".xlsx", ".xls", ".ods", ".csv"), SPREADSHEET_TYPE),
    **dict.fromkeys((".pptx", ".ppt", ".odp"), PRESENTATION_TYPE),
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
CONTROL_LIMIT = 32
UNSAFE_CHARACTERS = '/\\:*?"<>|'
UNKNOWN_TYPE = "application/octet-stream"
RECENT_FIRST = "modifiedTime desc"
READ_LIMIT = 40000
COMMENT_LIMIT = 200
DOWNLOAD_LIMIT = 50_000_000
PARSE_LIMIT = 25_000_000
UPLOAD_LIMIT = 100_000_000
NOT_FOUND = 404
EARLIEST = datetime.min.replace(tzinfo=UTC)
PARSE_ERRORS = (GoogleDriveFormatError, zipfile.BadZipFile, ParseError, PyPdfError, ValueError, KeyError)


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

        if file.mime_type == FOLDER_TYPE:
            raise GoogleDriveFolderReadError(name=file.name)

        extract = await self._extract(file=file)
        comments: list[GoogleDriveComment] = []

        if read.offset == 0:
            comments = [*extract.comments, *await self._drive_comments(file=file)]

        end = read.offset + READ_LIMIT

        return GoogleDriveFileDetail(
            file=_item(file=file),
            format=extract.format,
            content=extract.text[read.offset : end],
            offset=read.offset,
            next_offset=end if end < len(extract.text) else None,
            length=len(extract.text),
            comments=comments[:COMMENT_LIMIT],
            omitted_comments=max(0, len(comments) - COMMENT_LIMIT),
        )

    async def download(
        self, download: GoogleDriveFileDownload, workspace: WorkspaceBackend | None
    ) -> GoogleDriveFileDownloadDetail:
        target = DriveWorkspace(backend=workspace)
        file = await self._resolved(file_id=download.file)

        if file.mime_type == FOLDER_TYPE:
            raise GoogleDriveFolderReadError(name=file.name)

        export = EXPORTS.get(file.mime_type)

        if export is not None:
            mime_type, extension = (PDF_TYPE, ".pdf") if download.pdf else export
            data = await self.client.export(file_id=file.id, mime_type=mime_type)
        elif file.mime_type.startswith(GOOGLE_PREFIX):
            raise GoogleDriveUnreadableError(name=file.name, mime_type=file.mime_type)
        else:
            self._require_size(file=file, limit=DOWNLOAD_LIMIT)
            mime_type, extension = file.mime_type, ""
            data = await self.client.download(file_id=file.id)

        path = download.path or posixpath.join("drive", _file_name(name=file.name, extension=extension))
        saved = await target.write(path=path, data=data)

        return GoogleDriveFileDownloadDetail(
            file=_item(file=file), path=saved, mime_type=mime_type, size=len(data)
        )

    async def upload(
        self, upload: GoogleDriveFileUpload, workspace: WorkspaceBackend | None
    ) -> GoogleDriveFileListItem:
        source = DriveWorkspace(backend=workspace)
        folder = await self._folder(folder_id=upload.folder)
        name, data = await source.read(path=upload.path, limit=UPLOAD_LIMIT)
        extension = posixpath.splitext(name)[1].lower()
        target_type = None

        if upload.convert:
            target_type = CONVERSIONS.get(extension)

            if target_type is None:
                raise GoogleDriveWorkspaceError(f"Google Drive can't convert {extension or 'these'} files")

        uploaded = await self.client.upload(
            name=upload.name or name,
            folder=folder.id,
            target_type=target_type,
            data=data,
            content_type=CONTENT_TYPES.get(extension, UNKNOWN_TYPE),
        )
        return _item(file=uploaded)

    async def update(
        self, update: GoogleDriveFileUpdate, workspace: WorkspaceBackend | None
    ) -> GoogleDriveFileListItem:
        source = DriveWorkspace(backend=workspace)
        file = await self._resolved(file_id=update.file)

        if file.mime_type == FOLDER_TYPE:
            raise GoogleDriveFolderReadError(name=file.name)

        name, data = await source.read(path=update.path, limit=UPLOAD_LIMIT)
        updated = await self.client.update_content(
            file_id=file.id,
            data=data,
            content_type=CONTENT_TYPES.get(posixpath.splitext(name)[1].lower(), UNKNOWN_TYPE),
        )
        return _item(file=updated)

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

    async def _extract(self, file: GoogleApiFile) -> GoogleDriveExtract:
        if file.mime_type == DOCUMENT_TYPE:
            return render_document(document=await self.client.get_document(file_id=file.id))

        if file.mime_type == SPREADSHEET_TYPE:
            return render_spreadsheet(spreadsheet=await self.client.get_spreadsheet(file_id=file.id))

        if file.mime_type == PRESENTATION_TYPE:
            return render_presentation(presentation=await self.client.get_presentation(file_id=file.id))

        parser = PARSERS.get(file.mime_type)

        if parser is not None:
            self._require_size(file=file, limit=PARSE_LIMIT)
            data = await self.client.download(file_id=file.id)

            try:
                return await anyio.to_thread.run_sync(partial(parser, data))
            except PARSE_ERRORS as error:
                raise GoogleDriveParseError(
                    name=file.name, reason=str(error) or type(error).__name__
                ) from error

        if _textual(mime_type=file.mime_type):
            self._require_size(file=file, limit=PARSE_LIMIT)
            data = await self.client.download(file_id=file.id)
            return GoogleDriveExtract(format=file.mime_type, text=data.decode(errors="replace"))

        raise GoogleDriveUnreadableError(name=file.name, mime_type=file.mime_type)

    async def _drive_comments(self, file: GoogleApiFile) -> list[GoogleDriveComment]:
        return [
            _drive_comment(comment=comment)
            for comment in await self.client.list_comments(file_id=file.id)
            if not comment.deleted
        ]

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

    def _require_size(self, file: GoogleApiFile, limit: int) -> None:
        if file.size is not None and file.size > limit:
            raise GoogleDriveFileTooLargeError(name=file.name, size=file.size, limit=limit)

    def _visible(self, drive: str | None) -> bool:
        return not self.allowed or drive in self.allowed


def _drive_comment(comment: GoogleApiCommentDetail) -> GoogleDriveComment:
    return GoogleDriveComment(
        id=comment.id,
        kind=GoogleDriveCommentKind.DRIVE_COMMENT,
        author=comment.author.display_name if comment.author is not None else None,
        text=comment.content or "",
        created_at=comment.created_time,
        quoted=comment.quoted_file_content.value if comment.quoted_file_content is not None else None,
        resolved=comment.resolved,
        replies=[
            GoogleDriveReply(
                author=reply.author.display_name if reply.author is not None else None,
                text=reply.content or "",
                created_at=reply.created_time,
                action=reply.action,
            )
            for reply in comment.replies
            if not reply.deleted
        ],
    )


def _textual(mime_type: str) -> bool:
    return mime_type.startswith("text/") or mime_type in TEXT_TYPES


def _literal(value: str) -> str:
    escaped = value.replace("\\", "\\\\").replace("'", "\\'")
    return f"'{escaped}'"


def _file_name(name: str, extension: str) -> str:
    cleaned = "".join(
        "_" if character in UNSAFE_CHARACTERS or ord(character) < CONTROL_LIMIT else character
        for character in name
    )
    cleaned = cleaned.strip().lstrip(".") or "file"

    if extension and not cleaned.lower().endswith(extension):
        cleaned += extension

    return cleaned


def _safe_character(character: str) -> str:
    return "_" if character in UNSAFE_CHARACTERS or ord(character) < CONTROL_LIMIT else character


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
