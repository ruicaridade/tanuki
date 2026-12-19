import posixpath
import zipfile
from collections.abc import Callable, Sequence
from datetime import UTC, datetime
from functools import partial
from typing import override
from uuid import uuid7
from xml.etree.ElementTree import ParseError

import anyio.to_process
import anyio.to_thread
from pydantic import TypeAdapter
from pypdf.errors import PyPdfError

from tanuki.lib.plugin import ResourceFact
from tanuki.plugins.integrations.google_drive.api import GoogleApiCommentDetail, GoogleApiFile
from tanuki.plugins.integrations.google_drive.client import GoogleDriveClient
from tanuki.plugins.integrations.google_drive.errors import (
    GoogleDriveDriveNotAllowedError,
    GoogleDriveFileTooLargeError,
    GoogleDriveFileUnavailableError,
    GoogleDriveFolderOutsideDriveError,
    GoogleDriveFolderReadError,
    GoogleDriveFormatError,
    GoogleDriveNotFolderError,
    GoogleDriveParseError,
    GoogleDriveRequestError,
    GoogleDriveUnreadableError,
    GoogleDriveWorkspaceError,
)
from tanuki.plugins.integrations.google_drive.office import read_docx, read_pptx, read_xlsx
from tanuki.plugins.integrations.google_drive.pdf import read_pdf
from tanuki.plugins.integrations.google_drive.proto import GoogleDriveReadProtocol, GoogleDriveWriteProtocol
from tanuki.plugins.integrations.google_drive.render import (
    render_document,
    render_presentation,
    render_spreadsheet,
)
from tanuki.plugins.integrations.google_drive.schema import (
    GoogleDocCreate,
    GoogleDriveComment,
    GoogleDriveCommentCreate,
    GoogleDriveCommentDetail,
    GoogleDriveCommentKind,
    GoogleDriveCommentPage,
    GoogleDriveCommentsRead,
    GoogleDriveExtract,
    GoogleDriveFileDetail,
    GoogleDriveFileDownload,
    GoogleDriveFileDownloadDetail,
    GoogleDriveFileKind,
    GoogleDriveFileListItem,
    GoogleDriveFileRead,
    GoogleDriveFileUpdate,
    GoogleDriveFileUpload,
    GoogleDriveId,
    GoogleDriveReply,
    GoogleDriveSearch,
    GoogleDriveSearchDetail,
    GoogleSharedDriveListItem,
    WordEdit,
    WordEditDetail,
)
from tanuki.plugins.integrations.google_drive.word import edit_docx
from tanuki.plugins.integrations.google_drive.workspace import DriveWorkspace
from tanuki.proto import WorkspaceFiles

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
EMBEDDED_CURSOR = "embedded:"
DRIVE_CURSOR = "drive:"
EMBEDDED_TYPES = frozenset({DOCUMENT_TYPE, SPREADSHEET_TYPE, *PARSERS})
EMBEDDED_UNREADABLE = (
    "Comments and notes stored inside the file couldn't be read, so only Drive comments are listed"
)
DOWNLOAD_LIMIT = 50_000_000
PARSE_LIMIT = 25_000_000
UPLOAD_LIMIT = 100_000_000
NOT_FOUND = 404
FORBIDDEN = 403
BAD_REQUEST = 400
HIDDEN_THREADS = (
    "Google didn't return the discussion on suggested changes, so only the changes themselves show"
)
HIDDEN_SUGGESTIONS = (
    "Google withholds suggested changes from this connection's access level, so the text shows none; "
    "comments are still listed"
)
EARLIEST = datetime.min.replace(tzinfo=UTC)
PARSE_ERRORS = (GoogleDriveFormatError, zipfile.BadZipFile, ParseError, PyPdfError, ValueError, KeyError)


class GoogleDriveService(GoogleDriveReadProtocol, GoogleDriveWriteProtocol):
    def __init__(self, client: GoogleDriveClient, drives: Sequence[str], all_drives: bool) -> None:
        self.client = client
        self.allowed = frozenset(drives)
        self.all_drives = all_drives

    @override
    async def edit_word(
        self, edit: WordEdit, workspace: WorkspaceFiles | None, author: str
    ) -> WordEditDetail:
        source = DriveWorkspace(backend=workspace)
        _, data = await source.read(path=edit.path, limit=PARSE_LIMIT)
        revised = await anyio.to_process.run_sync(edit_docx, data, edit, author)
        path = await source.write(path=f"edited-{uuid7()}.docx", data=revised)
        return WordEditDetail(
            path=path,
            replacements=sum(change.occurrences for change in edit.replacements),
            tracked=edit.tracked,
        )

    @override
    async def list_drives(self) -> list[GoogleSharedDriveListItem]:
        return [
            GoogleSharedDriveListItem(id=drive.id, name=drive.name)
            for drive in await self.client.list_drives()
            if self._visible(drive=drive.id)
        ]

    @override
    async def search(self, search: GoogleDriveSearch) -> GoogleDriveSearchDetail:
        clauses = ["trashed = false"]
        drives: list[str | None] = [None] if self.all_drives else [*sorted(self.allowed)]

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

            if search.drive is not None and folder.drive_id != search.drive:
                raise GoogleDriveFolderOutsideDriveError(name=folder.name, drive=search.drive)

            clauses.append(f"{_literal(value=folder.id)} in parents")
            drives = [folder.drive_id]

        order_by = None if search.text is not None else RECENT_FIRST
        found: list[GoogleApiFile] = []
        incomplete = False

        for drive in drives:
            listed = await self.client.list_files(
                query=" and ".join(clauses), drive=drive, order_by=order_by, limit=search.limit
            )
            found.extend(listed.files)
            incomplete = incomplete or listed.incomplete_search

        visible = [file for file in found if self._visible(drive=file.drive_id)]

        if len(drives) > 1 and order_by is not None:
            visible.sort(key=lambda file: file.modified_time or EARLIEST, reverse=True)

        return GoogleDriveSearchDetail(
            files=[_item(file=file) for file in visible[: search.limit]],
            incomplete=incomplete or len(visible) > search.limit,
        )

    @override
    async def read(self, read: GoogleDriveFileRead) -> GoogleDriveFileDetail:
        file = await self._resolved(file_id=read.file)

        if file.mime_type == FOLDER_TYPE:
            raise GoogleDriveFolderReadError(name=file.name)

        extract = await self._extract(file=file)
        comments: list[GoogleDriveComment] = []
        next_cursor = None

        if read.offset == 0:
            comments, next_cursor = await self._comment_page(
                file=file, embedded=extract.comments, cursor=None
            )

        end = read.offset + READ_LIMIT

        return GoogleDriveFileDetail(
            file=_item(file=file),
            format=extract.format,
            content=extract.text[read.offset : end],
            offset=read.offset,
            next_offset=end if end < len(extract.text) else None,
            length=len(extract.text),
            comments=comments,
            next_comment_cursor=next_cursor,
            notices=extract.notices,
        )

    @override
    async def comments(self, read: GoogleDriveCommentsRead) -> GoogleDriveCommentPage:
        file = await self._resolved(file_id=read.file)

        if file.mime_type == FOLDER_TYPE:
            raise GoogleDriveFolderReadError(name=file.name)

        embedded: list[GoogleDriveComment] = []
        notices: list[str] = []

        if not (read.cursor or "").startswith(DRIVE_CURSOR) and file.mime_type in EMBEDDED_TYPES:
            try:
                extract = await self._extract(file=file)
                embedded = extract.comments
                notices.extend(extract.notices)
            except (
                GoogleDriveParseError,
                GoogleDriveFileTooLargeError,
                GoogleDriveRequestError,
                GoogleDriveUnreadableError,
            ) as error:
                notices.append(f"{EMBEDDED_UNREADABLE}: {error}")

        comments, next_cursor = await self._comment_page(file=file, embedded=embedded, cursor=read.cursor)
        return GoogleDriveCommentPage(
            file=_item(file=file), comments=comments, next_cursor=next_cursor, notices=notices
        )

    @override
    async def download(
        self, download: GoogleDriveFileDownload, workspace: WorkspaceFiles | None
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

        path = download.path or posixpath.join(
            "drive", file.id, _file_name(name=file.name, extension=extension)
        )
        saved = await target.write(path=path, data=data)

        return GoogleDriveFileDownloadDetail(
            file=_item(file=file), path=saved, mime_type=mime_type, size=len(data)
        )

    @override
    async def location(self, reference: str) -> ResourceFact:
        file = await self.client.get_file(file_id=TypeAdapter(GoogleDriveId).validate_python(reference))
        source = file.drive_id or ""
        if file.mime_type == SHORTCUT_TYPE and file.shortcut_details is not None:
            file = await self.client.get_file(file_id=file.shortcut_details.target_id)
        return ResourceFact(identity=file.id, scope=file.drive_id or "", additional_scopes=(source,))

    @override
    async def upload(
        self, upload: GoogleDriveFileUpload, workspace: WorkspaceFiles | None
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

    @override
    async def update(
        self, update: GoogleDriveFileUpdate, workspace: WorkspaceFiles | None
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

    @override
    async def create_document(self, create: GoogleDocCreate) -> GoogleDriveFileListItem:
        folder = await self._folder(folder_id=create.folder)
        created = await self.client.create_document(
            name=create.name, folder=folder.id, markdown=create.markdown
        )
        return _item(file=created)

    @override
    async def add_comment(self, comment: GoogleDriveCommentCreate) -> GoogleDriveCommentDetail:
        file = await self._resolved(file_id=comment.file)
        created = await self.client.create_comment(file_id=file.id, text=comment.text)
        return GoogleDriveCommentDetail(id=created.id, file=_item(file=file))

    async def _extract(self, file: GoogleApiFile) -> GoogleDriveExtract:
        if file.mime_type == DOCUMENT_TYPE:
            return await self._document(file=file)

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

    async def _document(self, file: GoogleApiFile) -> GoogleDriveExtract:
        try:
            document = await self.client.get_document(file_id=file.id, suggestions=True, threads=True)
            return render_document(document=document)
        except GoogleDriveRequestError as error:
            if error.status_code not in (BAD_REQUEST, FORBIDDEN):
                raise

        try:
            document = await self.client.get_document(file_id=file.id, suggestions=True, threads=False)
            return _noticed(extract=render_document(document=document), notice=HIDDEN_THREADS)
        except GoogleDriveRequestError as error:
            if error.status_code != FORBIDDEN:
                raise

        document = await self.client.get_document(file_id=file.id, suggestions=False, threads=False)
        return _noticed(extract=render_document(document=document), notice=HIDDEN_SUGGESTIONS)

    async def _comment_page(
        self, file: GoogleApiFile, embedded: list[GoogleDriveComment], cursor: str | None
    ) -> tuple[list[GoogleDriveComment], str | None]:
        if cursor is not None and cursor.startswith(DRIVE_CURSOR):
            return await self._drive_comments(file=file, page=cursor.removeprefix(DRIVE_CURSOR))

        offset = 0 if cursor is None else int(cursor.removeprefix(EMBEDDED_CURSOR))
        end = offset + COMMENT_LIMIT

        if end < len(embedded):
            return embedded[offset:end], f"{EMBEDDED_CURSOR}{end}"

        drive, next_cursor = await self._drive_comments(file=file, page=None)
        return [*embedded[offset:end], *drive], next_cursor

    async def _drive_comments(
        self, file: GoogleApiFile, page: str | None
    ) -> tuple[list[GoogleDriveComment], str | None]:
        listed = await self.client.list_comments(file_id=file.id, page=page)
        comments = [_drive_comment(comment=comment) for comment in listed.comments if not comment.deleted]
        token = listed.next_page_token
        return comments, None if token is None else f"{DRIVE_CURSOR}{token}"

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
        return self.all_drives or drive in self.allowed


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


def _noticed(extract: GoogleDriveExtract, notice: str) -> GoogleDriveExtract:
    return extract.model_copy(update={"notices": [*extract.notices, notice]})


def _textual(mime_type: str) -> bool:
    return mime_type.startswith("text/") or mime_type in TEXT_TYPES


def _literal(value: str) -> str:
    escaped = value.replace("\\", "\\\\").replace("'", "\\'")
    return f"'{escaped}'"


def _file_name(name: str, extension: str) -> str:
    cleaned = "".join(_safe_character(character=character) for character in name)
    cleaned = cleaned.strip().lstrip(".") or "file"

    if extension and not cleaned.lower().endswith(extension):
        cleaned += extension

    return cleaned


def _safe_character(character: str) -> str:
    return "_" if character in UNSAFE_CHARACTERS or ord(character) < CONTROL_LIMIT else character


def _item(file: GoogleApiFile) -> GoogleDriveFileListItem:
    return GoogleDriveFileListItem(
        version=file.version,
        id=file.id,
        name=file.name,
        mime_type=file.mime_type,
        modified_at=file.modified_time,
        url=file.web_view_link,
        drive=file.drive_id,
        folder=file.parents[0] if file.parents else None,
    )
