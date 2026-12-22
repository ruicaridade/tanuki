import logging
import re
from collections.abc import AsyncIterator
from typing import override
from uuid import uuid4

import httpx2
from pydantic import BaseModel, TypeAdapter, ValidationError

from tanuki.lib.failures import WriteFailures
from tanuki.plugins.integrations.google_drive.api import (
    GoogleApiComment,
    GoogleApiCommentCreate,
    GoogleApiCommentList,
    GoogleApiDocument,
    GoogleApiDrive,
    GoogleApiDriveList,
    GoogleApiError,
    GoogleApiFile,
    GoogleApiFileCreate,
    GoogleApiFileList,
    GoogleApiFileRevise,
    GoogleApiPresentation,
    GoogleApiSpreadsheet,
)
from tanuki.plugins.integrations.google_drive.auth import GoogleServiceAccount, GoogleTokens
from tanuki.plugins.integrations.google_drive.errors import (
    GoogleDriveRefusedError,
    GoogleDriveRequestError,
    GoogleDriveUnavailableError,
)

FAILURES = WriteFailures(
    uncertain=GoogleDriveRequestError,
    unavailable=GoogleDriveUnavailableError,
    refused=GoogleDriveRefusedError,
)
FILES_PATH = "drive/v3/files"
DRIVES_PATH = "drive/v3/drives"
UPLOAD_PATH = "upload/drive/v3/files"
FILE_FIELDS = (
    "id,name,mimeType,version,trashed,createdTime,modifiedTime,webViewLink,driveId,parents,size,"
    "shortcutDetails(targetId)"
)
DOCUMENT_TYPE = "application/vnd.google-apps.document"
ALL_DRIVES = (("supportsAllDrives", "true"),)
DRIVE_PAGE_SIZE = 100
DRIVE_PAGE_LIMIT = 10
SEARCH_PAGE_LIMIT = 10
DOCS_URL = "https://docs.googleapis.com/v1/documents"
SHEETS_URL = "https://sheets.googleapis.com/v4/spreadsheets"
SLIDES_URL = "https://slides.googleapis.com/v1/presentations"
COMMENT_FIELDS = (
    "comments(id,author(displayName),content,createdTime,resolved,deleted,quotedFileContent(value),"
    "replies(author(displayName),content,createdTime,action,deleted)),nextPageToken"
)
SHEET_FIELDS = "sheets(properties(title),data(startRow,startColumn,rowData(values(formattedValue,note))))"
SLIDE_FIELDS = "slides(pageElements,slideProperties(notesPage(pageElements,notesProperties)))"
DETAIL_LIMIT = 500
HTTP_LOGGER = "httpx2"
GOOGLE_QUERY = re.compile(r"(https://[A-Za-z0-9.-]*googleapis\.com/[^?\s\"'<>]*)\?[^\s\"'<>]*")
REDACTED_QUERY = r"\1?[redacted]"
JSON_HEADERS = {"Content-Type": "application/json"}
FILE = TypeAdapter(GoogleApiFile)
FILES = TypeAdapter(GoogleApiFileList)
DRIVES = TypeAdapter(GoogleApiDriveList)
COMMENT = TypeAdapter(GoogleApiComment)
COMMENTS = TypeAdapter(GoogleApiCommentList)
DOCUMENT = TypeAdapter(GoogleApiDocument)
SPREADSHEET = TypeAdapter(GoogleApiSpreadsheet)
PRESENTATION = TypeAdapter(GoogleApiPresentation)


class GoogleQueryFilter(logging.Filter):
    @override
    def filter(self, record: logging.LogRecord) -> bool:
        if isinstance(record.msg, str):
            record.msg = hide_queries(text=record.msg)

        if isinstance(record.args, tuple):
            record.args = tuple(
                hide_queries(text=str(argument)) if isinstance(argument, str | httpx2.URL) else argument
                for argument in record.args
            )

        return True


def hide_queries(text: str) -> str:
    return GOOGLE_QUERY.sub(REDACTED_QUERY, text)


class GoogleDriveClient:
    def __init__(self, http: httpx2.AsyncClient, tokens: GoogleTokens, account: GoogleServiceAccount) -> None:
        self.http = http
        self.tokens = tokens
        self.account = account

    async def list_files(
        self, *, query: str, drive: str | None, order_by: str | None, limit: int
    ) -> GoogleApiFileList:
        found: list[GoogleApiFile] = []
        incomplete = False
        page = None
        pages = 0
        async for listed in self.file_pages(query=query, drive=drive, order_by=order_by, page_size=limit):
            found.extend(listed.files)
            incomplete = incomplete or listed.incomplete_search
            page = listed.next_page_token
            pages += 1
            if len(found) >= limit or pages >= SEARCH_PAGE_LIMIT:
                break

        return GoogleApiFileList(
            files=found[:limit], next_page_token=page, incomplete_search=incomplete or page is not None
        )

    async def file_pages(
        self, *, query: str, drive: str | None, order_by: str | None, page_size: int
    ) -> AsyncIterator[GoogleApiFileList]:
        base = [
            ("q", query),
            ("pageSize", str(page_size)),
            ("fields", f"files({FILE_FIELDS}),nextPageToken,incompleteSearch"),
            ("includeItemsFromAllDrives", "true"),
            *ALL_DRIVES,
        ]

        if drive is None:
            base.append(("corpora", "allDrives"))
        else:
            base.extend((("corpora", "drive"), ("driveId", drive)))

        if order_by is not None:
            base.append(("orderBy", order_by))

        page: str | None = None
        while True:
            params = [*base, ("pageToken", page)] if page is not None else base
            response = await self._send(method="GET", path=FILES_PATH, params=tuple(params))
            listed = _parse(adapter=FILES, response=response)
            yield listed
            page = listed.next_page_token
            if page is None:
                return

    async def get_file(self, file_id: str) -> GoogleApiFile:
        response = await self._send(
            method="GET", path=f"{FILES_PATH}/{file_id}", params=(("fields", FILE_FIELDS), *ALL_DRIVES)
        )
        return _parse(adapter=FILE, response=response)

    async def export(self, file_id: str, mime_type: str) -> bytes:
        response = await self._send(
            method="GET", path=f"{FILES_PATH}/{file_id}/export", params=(("mimeType", mime_type),)
        )
        return response.content

    async def download(self, file_id: str) -> bytes:
        response = await self._send(
            method="GET", path=f"{FILES_PATH}/{file_id}", params=(("alt", "media"), *ALL_DRIVES)
        )
        return response.content

    async def list_drives(self) -> list[GoogleApiDrive]:
        found: list[GoogleApiDrive] = []
        page: str | None = None

        for _ in range(DRIVE_PAGE_LIMIT):
            params = [("pageSize", str(DRIVE_PAGE_SIZE))]

            if page is not None:
                params.append(("pageToken", page))

            response = await self._send(method="GET", path=DRIVES_PATH, params=tuple(params))
            listed = _parse(adapter=DRIVES, response=response)
            found.extend(listed.drives)
            page = listed.next_page_token

            if page is None:
                break

        return found

    async def create_document(self, name: str, folder: str, markdown: str) -> GoogleApiFile:
        boundary = uuid4().hex
        metadata = GoogleApiFileCreate(name=name, mime_type=DOCUMENT_TYPE, parents=[folder])
        body = (
            f"--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n"
            f"{metadata.model_dump_json(by_alias=True)}\r\n"
            f"--{boundary}\r\nContent-Type: text/markdown; charset=UTF-8\r\n\r\n"
            f"{markdown}\r\n--{boundary}--"
        )
        response = await self._send(
            method="POST",
            path=UPLOAD_PATH,
            params=(("uploadType", "multipart"), ("fields", FILE_FIELDS), *ALL_DRIVES),
            content=body.encode(),
            headers={"Content-Type": f"multipart/related; boundary={boundary}"},
        )
        return _parse(adapter=FILE, response=response)

    async def create_comment(self, file_id: str, text: str) -> GoogleApiComment:
        response = await self._send(
            method="POST",
            path=f"{FILES_PATH}/{file_id}/comments",
            params=(("fields", "id"),),
            body=GoogleApiCommentCreate(content=text),
        )
        return _parse(adapter=COMMENT, response=response)

    async def list_comments(self, file_id: str, page: str | None) -> GoogleApiCommentList:
        params = [("fields", COMMENT_FIELDS), ("pageSize", str(DRIVE_PAGE_SIZE))]

        if page is not None:
            params.append(("pageToken", page))

        response = await self._send(
            method="GET", path=f"{FILES_PATH}/{file_id}/comments", params=tuple(params)
        )
        return _parse(adapter=COMMENTS, response=response)

    async def get_document(self, file_id: str, suggestions: bool, threads: bool) -> GoogleApiDocument:
        mode = "SUGGESTIONS_INLINE" if suggestions else "PREVIEW_WITHOUT_SUGGESTIONS"
        params = [("includeTabsContent", "true"), ("suggestionsViewMode", mode), ("fields", "tabs")]

        if threads:
            params = [
                *params[:2],
                ("commentsViewMode", "COMMENTS_VIEW_MODE_INCLUDED"),
                ("fields", "tabs,suggestions"),
            ]

        response = await self._send(method="GET", path=f"{DOCS_URL}/{file_id}", params=tuple(params))
        return _parse(adapter=DOCUMENT, response=response)

    async def get_spreadsheet(self, file_id: str) -> GoogleApiSpreadsheet:
        response = await self._send(
            method="GET",
            path=f"{SHEETS_URL}/{file_id}",
            params=(("includeGridData", "true"), ("fields", SHEET_FIELDS)),
        )
        return _parse(adapter=SPREADSHEET, response=response)

    async def get_presentation(self, file_id: str) -> GoogleApiPresentation:
        response = await self._send(
            method="GET", path=f"{SLIDES_URL}/{file_id}", params=(("fields", SLIDE_FIELDS),)
        )
        return _parse(adapter=PRESENTATION, response=response)

    async def upload(
        self, *, name: str, folder: str, target_type: str | None, data: bytes, content_type: str
    ) -> GoogleApiFile:
        metadata = GoogleApiFileCreate(name=name, mime_type=target_type, parents=[folder])
        return await self._upload(
            method="POST", path=UPLOAD_PATH, metadata=metadata, data=data, content_type=content_type
        )

    async def update_content(self, file_id: str, data: bytes, content_type: str) -> GoogleApiFile:
        return await self._upload(
            method="PATCH",
            path=f"{UPLOAD_PATH}/{file_id}",
            metadata=GoogleApiFileRevise(),
            data=data,
            content_type=content_type,
        )

    async def _upload(
        self, *, method: str, path: str, metadata: BaseModel, data: bytes, content_type: str
    ) -> GoogleApiFile:
        session = await self._send(
            method=method,
            path=path,
            params=(("uploadType", "resumable"), ("fields", FILE_FIELDS), *ALL_DRIVES),
            body=metadata,
            headers={"X-Upload-Content-Type": content_type, "X-Upload-Content-Length": str(len(data))},
        )
        location = session.headers.get("Location")

        if location is None:
            raise GoogleDriveRequestError(
                status_code=session.status_code, detail="Google Drive didn't start the upload"
            )

        response = await self._send(
            method="PUT", path=location, content=data, headers={"Content-Type": content_type}
        )
        return _parse(adapter=FILE, response=response)

    async def _send(
        self,
        *,
        method: str,
        path: str,
        params: tuple[tuple[str, str], ...] | None = None,
        body: BaseModel | None = None,
        content: bytes | None = None,
        headers: dict[str, str] | None = None,
    ) -> httpx2.Response:
        token = await self.tokens.token(http=self.http, account=self.account)
        sent_headers = {"Authorization": f"Bearer {token.get_secret_value()}"}

        if body is not None:
            content = body.model_dump_json(by_alias=True, exclude_none=True).encode()
            sent_headers.update(JSON_HEADERS)

        sent_headers.update(headers or {})

        try:
            response = await self.http.request(
                method=method, url=path, params=params, content=content, headers=sent_headers
            )
        except httpx2.HTTPError as error:
            raise FAILURES.unanswered(error=error)(
                status_code=None, detail=f"couldn't reach Google Drive ({type(error).__name__})"
            ) from error

        if not response.is_success:
            raise FAILURES.answered(response=response)(
                status_code=response.status_code, detail=_detail(response=response)
            )

        return response


def _parse[Parsed](adapter: TypeAdapter[Parsed], response: httpx2.Response) -> Parsed:
    try:
        return adapter.validate_json(response.content)
    except ValidationError as error:
        raise GoogleDriveRequestError(
            status_code=response.status_code, detail=f"Google Drive sent an unexpected response: {error}"
        ) from error


def _detail(response: httpx2.Response) -> str:
    try:
        parsed = GoogleApiError.model_validate_json(response.content)
    except ValidationError:
        return response.reason_phrase or "request failed"

    if parsed.error is None or parsed.error.message is None:
        return response.reason_phrase or "request failed"

    return parsed.error.message[:DETAIL_LIMIT]
