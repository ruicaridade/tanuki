import logging
import re
from collections.abc import Awaitable
from http import HTTPStatus
from typing import Any, override
from urllib.parse import urlsplit

import httpx2
from aiohttp import ClientConnectorError, ClientError, ConnectionTimeoutError
from pydantic import ValidationError
from slack_sdk.errors import SlackApiError, SlackClientError
from slack_sdk.http_retry.builtin_async_handlers import AsyncConnectionErrorRetryHandler
from slack_sdk.web.async_client import AsyncWebClient
from slack_sdk.web.async_slack_response import AsyncSlackResponse

from tanuki.plugins.integrations.slack.errors import (
    SlackApiCallError,
    SlackRefusedError,
    SlackUnavailableError,
    SlackUploadUnconfirmedError,
)
from tanuki.plugins.integrations.slack.files import describe_size
from tanuki.plugins.integrations.slack.schema import (
    SlackAppCreation,
    SlackErrorDetail,
    SlackFile,
    SlackFileInfo,
    SlackInstallation,
    SlackManifest,
    SlackManifestUpdate,
    SlackMemberDetail,
    SlackPostedMessage,
    SlackReplies,
    SlackThreadMessage,
    SlackTokenRotation,
    SlackUploadedFile,
    SlackUploadedFiles,
)

UNCERTAIN_ERRORS = frozenset({"fatal_error", "internal_error", "service_unavailable"})
PASSING_ERRORS = frozenset({"ratelimited", "rate_limited", "request_timeout", "team_added_to_org"})
REPLIES_PAGE_SIZE = 200
REPLIES_PAGE_LIMIT = 10
FILE_HOST = "slack.com"
HTML_MEDIA_TYPE = "text/html"
FILE_PATH = "/files-pri/"
HTTP_LOGGER = "httpx2"
SDK_LOGGER = "tanuki.plugins.integrations.slack.sdk"
FILE_URL = re.compile(r"(https?://(?:[A-Za-z0-9-]+\.)*slack(?:-edge)?\.com)/[^\s\"'<>]*")
REDACTED_PATH = r"\1/[redacted]"


class SlackFileUrlFilter(logging.Filter):
    @override
    def filter(self, record: logging.LogRecord) -> bool:
        if isinstance(record.msg, str):
            record.msg = hide_file_urls(text=record.msg)

        if isinstance(record.args, tuple):
            record.args = tuple(
                hide_file_urls(text=str(argument)) if isinstance(argument, str | httpx2.URL) else argument
                for argument in record.args
            )

        return True


def hide_file_urls(text: str) -> str:
    return FILE_URL.sub(REDACTED_PATH, text)


class SlackApiService:
    def __init__(self, client: AsyncWebClient, http: httpx2.AsyncClient) -> None:
        self.client = client
        self.http = http
        self.writes = AsyncWebClient(
            base_url=client.base_url,
            session=client.session,
            logger=client.logger,
            retry_handlers=[
                handler
                for handler in client.retry_handlers
                if not isinstance(handler, AsyncConnectionErrorRetryHandler)
            ],
        )

    async def rotate_token(self, refresh_token: str) -> SlackTokenRotation:
        data = await _call(request=self.client.tooling_tokens_rotate(refresh_token=refresh_token))
        return _parse(schema=SlackTokenRotation, data=data)

    async def create_app(self, token: str, manifest: SlackManifest) -> SlackAppCreation:
        request = self.client.apps_manifest_create(token=token, manifest=manifest.model_dump_json())
        return _parse(schema=SlackAppCreation, data=await _call(request=request))

    async def update_app(self, token: str, app_id: str, manifest: SlackManifest) -> SlackManifestUpdate:
        request = self.client.apps_manifest_update(
            token=token,
            app_id=app_id,
            manifest=manifest.model_dump_json(),
        )
        return _parse(schema=SlackManifestUpdate, data=await _call(request=request))

    async def delete_app(self, token: str, app_id: str) -> None:
        await _call(request=self.client.apps_manifest_delete(token=token, app_id=app_id))

    async def exchange_code(
        self, client_id: str, client_secret: str, code: str, redirect_uri: str
    ) -> SlackInstallation:
        request = self.client.oauth_v2_access(
            client_id=client_id,
            client_secret=client_secret,
            code=code,
            redirect_uri=redirect_uri,
        )
        return _parse(schema=SlackInstallation, data=await _call(request=request))

    async def post_message(self, token: str, channel: str, thread_ts: str | None, text: str) -> str:
        request = self.writes.chat_postMessage(
            token=token,
            channel=channel,
            thread_ts=thread_ts,
            markdown_text=text,
            unfurl_links=False,
            unfurl_media=False,
        )
        return _parse(schema=SlackPostedMessage, data=await _call(request=request)).ts

    async def post_ephemeral(
        self, token: str, channel: str, user: str, thread_ts: str | None, text: str
    ) -> None:
        request = self.client.chat_postEphemeral(
            token=token,
            channel=channel,
            user=user,
            thread_ts=thread_ts,
            markdown_text=text,
        )
        await _call(request=request)

    async def read_member(self, token: str, user_id: str) -> SlackMemberDetail:
        request = self.client.users_info(token=token, user=user_id)
        return _parse(schema=SlackMemberDetail, data=await _call(request=request))

    async def read_file_info(self, token: str, file_id: str) -> SlackFile:
        request = self.client.files_info(token=token, file=file_id)
        return _parse(schema=SlackFileInfo, data=await _call(request=request)).file

    async def set_icon(self, token: str, app_id: str, image: bytes) -> None:
        await _call(request=self.client.apps_icon_set(token=token, app_id=app_id, file=image))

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
    ) -> SlackUploadedFile:
        request = self.writes.files_upload_v2(
            token=token,
            channel=channel,
            thread_ts=thread_ts,
            file=content,
            filename=filename,
            title=title,
            alt_txt=alt_text,
            initial_comment=comment,
        )

        try:
            data = await request
        except SlackApiError as error:
            raise SlackApiCallError(reason=_describe_error(data=error.response.data)) from error
        except (SlackClientError, ClientError, TimeoutError) as error:
            raise SlackUploadUnconfirmedError(
                reason=hide_file_urls(text=str(error)) or type(error).__name__
            ) from error

        uploaded = _parse(schema=SlackUploadedFiles, data=data.data)

        if not uploaded.files:
            raise SlackApiCallError(reason="Slack didn't say which file it stored")

        return uploaded.files[0]

    async def download_file(self, token: str, url: str, limit: int) -> bytes:
        try:
            location = urlsplit(url)
            host = location.hostname or ""
        except ValueError as error:
            raise SlackApiCallError(reason="the file link is malformed") from error

        if location.scheme != "https" or (host != FILE_HOST and not host.endswith(f".{FILE_HOST}")):
            raise SlackApiCallError(reason=f"{url!r} isn't a Slack file link")

        too_large = f"it's larger than the {describe_size(size=limit)} limit"

        try:
            async with self.http.stream(
                method="GET", url=url, headers={"Authorization": f"Bearer {token}"}
            ) as response:
                if response.status_code != httpx2.codes.OK:
                    raise SlackApiCallError(reason=f"Slack answered the download with {response.status_code}")

                attachment = "attachment" in response.headers.get("content-disposition", "").lower()
                served = not response.history and FILE_PATH in response.url.path

                if response.headers.get("content-type", "").startswith(HTML_MEDIA_TYPE) and not (
                    attachment or served
                ):
                    raise SlackApiCallError(
                        reason="Slack sent a sign-in page instead of the file; the app may lack files:read"
                    )

                declared = response.headers.get("content-length")

                if declared is not None and declared.isdigit() and int(declared) > limit:
                    raise SlackApiCallError(reason=too_large)

                body = bytearray()

                async for chunk in response.aiter_bytes():
                    body.extend(chunk)

                    if len(body) > limit:
                        raise SlackApiCallError(reason=too_large)
        except (httpx2.HTTPError, httpx2.InvalidURL) as error:
            raise SlackApiCallError(reason=f"couldn't download the file ({type(error).__name__})") from error

        return bytes(body)

    async def set_status(self, token: str, channel: str, thread_ts: str, status: str) -> None:
        request = self.client.assistant_threads_setStatus(
            token=token, channel_id=channel, thread_ts=thread_ts, status=status
        )
        await _call(request=request)

    async def add_reaction(self, token: str, channel: str, ts: str, name: str) -> None:
        await _call(request=self.client.reactions_add(token=token, channel=channel, timestamp=ts, name=name))

    async def read_history(self, token: str, channel: str) -> None:
        await _call(request=self.client.conversations_history(token=token, channel=channel, limit=1))

    async def list_replies(
        self, token: str, channel: str, ts: str, oldest: str | None, latest: str
    ) -> list[SlackThreadMessage]:
        messages: list[SlackThreadMessage] = []
        cursor: str | None = None

        for _ in range(REPLIES_PAGE_LIMIT):
            request = self.client.conversations_replies(
                token=token,
                channel=channel,
                ts=ts,
                oldest=oldest,
                latest=latest,
                limit=REPLIES_PAGE_SIZE,
                cursor=cursor,
            )
            page = _parse(schema=SlackReplies, data=await _call(request=request))
            messages.extend(page.messages)
            cursor = page.response_metadata.next_cursor if page.response_metadata else ""

            if not cursor:
                break

        return messages


async def _call(request: Awaitable[AsyncSlackResponse]) -> Any:
    try:
        response = await request
    except SlackApiError as error:
        raise _classify(error=error) from error
    except (ClientConnectorError, ConnectionTimeoutError) as error:
        raise SlackUnavailableError(reason=hide_file_urls(text=str(error))) from error
    except (SlackClientError, ClientError, TimeoutError) as error:
        raise SlackApiCallError(reason=hide_file_urls(text=str(error)) or type(error).__name__) from error

    return response.data


def _parse[
    Parsed: SlackTokenRotation
    | SlackAppCreation
    | SlackManifestUpdate
    | SlackInstallation
    | SlackPostedMessage
    | SlackMemberDetail
    | SlackReplies
    | SlackUploadedFiles
    | SlackFileInfo
](schema: type[Parsed], data: Any) -> Parsed:
    try:
        return schema.model_validate(data)
    except ValidationError as error:
        raise SlackApiCallError(reason=f"Slack returned an unexpected response: {error}") from error


def _classify(error: SlackApiError) -> SlackApiCallError:
    response = error.response

    if not isinstance(response, AsyncSlackResponse):
        return SlackApiCallError(reason="Slack returned an unreadable response")

    reason = _describe_error(data=response.data)

    if response.status_code == HTTPStatus.TOO_MANY_REQUESTS:
        return SlackUnavailableError(reason=reason)

    try:
        code = SlackErrorDetail.model_validate(response.data).error
    except ValidationError:
        return SlackApiCallError(reason=reason)

    if response.status_code >= HTTPStatus.INTERNAL_SERVER_ERROR or code in UNCERTAIN_ERRORS:
        return SlackApiCallError(reason=reason)

    if code in PASSING_ERRORS:
        return SlackUnavailableError(reason=reason)

    return SlackRefusedError(reason=reason)


def _describe_error(data: Any) -> str:
    try:
        detail = SlackErrorDetail.model_validate(data)
    except ValidationError:
        return "Slack returned an error"

    messages = [
        f"{item.message} ({item.pointer})" if item.pointer is not None else item.message
        for item in detail.errors
    ]
    return f"{detail.error}: {'; '.join(messages)}" if messages else detail.error
