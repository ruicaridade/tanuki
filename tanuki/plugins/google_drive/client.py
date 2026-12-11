from uuid import uuid4

import httpx2
from pydantic import BaseModel, TypeAdapter, ValidationError

from tanuki.plugins.google_drive.api import (
    GoogleApiComment,
    GoogleApiCommentCreate,
    GoogleApiDrive,
    GoogleApiDriveList,
    GoogleApiError,
    GoogleApiFile,
    GoogleApiFileCreate,
    GoogleApiFileList,
)
from tanuki.plugins.google_drive.auth import GoogleServiceAccount, GoogleTokens
from tanuki.plugins.google_drive.errors import GoogleDriveRequestError

FILES_PATH = "drive/v3/files"
DRIVES_PATH = "drive/v3/drives"
UPLOAD_PATH = "upload/drive/v3/files"
FILE_FIELDS = "id,name,mimeType,modifiedTime,webViewLink,driveId,parents,size,shortcutDetails(targetId)"
DOCUMENT_TYPE = "application/vnd.google-apps.document"
ALL_DRIVES = (("supportsAllDrives", "true"),)
DRIVE_PAGE_SIZE = 100
DRIVE_PAGE_LIMIT = 10
DETAIL_LIMIT = 500
JSON_HEADERS = {"Content-Type": "application/json"}
FILE = TypeAdapter(GoogleApiFile)
FILES = TypeAdapter(GoogleApiFileList)
DRIVES = TypeAdapter(GoogleApiDriveList)
COMMENT = TypeAdapter(GoogleApiComment)


class GoogleDriveClient:
    def __init__(self, http: httpx2.AsyncClient, tokens: GoogleTokens, account: GoogleServiceAccount) -> None:
        self.http = http
        self.tokens = tokens
        self.account = account

    async def list_files(
        self, *, query: str, drive: str | None, order_by: str | None, limit: int
    ) -> list[GoogleApiFile]:
        params = [
            ("q", query),
            ("pageSize", str(limit)),
            ("fields", f"files({FILE_FIELDS})"),
            ("includeItemsFromAllDrives", "true"),
            *ALL_DRIVES,
        ]

        if drive is None:
            params.append(("corpora", "allDrives"))
        else:
            params.extend((("corpora", "drive"), ("driveId", drive)))

        if order_by is not None:
            params.append(("orderBy", order_by))

        response = await self._send(method="GET", path=FILES_PATH, params=tuple(params))
        return _parse(adapter=FILES, response=response).files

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

    async def _send(
        self,
        *,
        method: str,
        path: str,
        params: tuple[tuple[str, str], ...] = (),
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
            raise GoogleDriveRequestError(
                status_code=None, detail=f"couldn't reach Google Drive ({type(error).__name__})"
            ) from error

        if not response.is_success:
            raise GoogleDriveRequestError(status_code=response.status_code, detail=_detail(response=response))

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
