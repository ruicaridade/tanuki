from collections.abc import Awaitable
from typing import override

from aiohttp import ClientError
from pydantic import ValidationError
from slack_sdk.errors import SlackApiError, SlackClientError
from slack_sdk.web.async_client import AsyncWebClient
from slack_sdk.web.async_slack_response import AsyncSlackResponse

from tanuki.plugins.slack.errors import SlackApiCallError
from tanuki.plugins.slack.proto import SlackApiProtocol
from tanuki.plugins.slack.schema import (
    SlackAppCreation,
    SlackErrorDetail,
    SlackInstallation,
    SlackManifest,
    SlackManifestUpdate,
    SlackMemberDetail,
    SlackPostedMessage,
    SlackReplies,
    SlackThreadMessage,
    SlackTokenRotation,
)

REPLIES_PAGE_SIZE = 200
REPLIES_PAGE_LIMIT = 10


class SlackApiService(SlackApiProtocol):
    def __init__(self, client: AsyncWebClient) -> None:
        self.client = client

    @override
    async def rotate_token(self, refresh_token: str) -> SlackTokenRotation:
        data = await _call(request=self.client.tooling_tokens_rotate(refresh_token=refresh_token))
        return _parse(schema=SlackTokenRotation, data=data)

    @override
    async def create_app(self, token: str, manifest: SlackManifest) -> SlackAppCreation:
        request = self.client.apps_manifest_create(token=token, manifest=manifest.model_dump_json())
        return _parse(schema=SlackAppCreation, data=await _call(request=request))

    @override
    async def update_app(self, token: str, app_id: str, manifest: SlackManifest) -> SlackManifestUpdate:
        request = self.client.apps_manifest_update(
            token=token,
            app_id=app_id,
            manifest=manifest.model_dump_json(),
        )
        return _parse(schema=SlackManifestUpdate, data=await _call(request=request))

    @override
    async def delete_app(self, token: str, app_id: str) -> None:
        await _call(request=self.client.apps_manifest_delete(token=token, app_id=app_id))

    @override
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

    @override
    async def post_message(self, token: str, channel: str, thread_ts: str | None, text: str) -> str:
        request = self.client.chat_postMessage(
            token=token,
            channel=channel,
            thread_ts=thread_ts,
            markdown_text=text,
            unfurl_links=False,
            unfurl_media=False,
        )
        return _parse(schema=SlackPostedMessage, data=await _call(request=request)).ts

    @override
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

    @override
    async def read_member(self, token: str, user_id: str) -> SlackMemberDetail:
        request = self.client.users_info(token=token, user=user_id)
        return _parse(schema=SlackMemberDetail, data=await _call(request=request))

    @override
    async def set_icon(self, token: str, app_id: str, image: bytes) -> None:
        await _call(request=self.client.apps_icon_set(token=token, app_id=app_id, file=image))

    @override
    async def upload_image(
        self, *, token: str, channel: str, thread_ts: str | None, image: bytes, filename: str, title: str
    ) -> None:
        request = self.client.files_upload_v2(
            token=token,
            channel=channel,
            thread_ts=thread_ts,
            file=image,
            filename=filename,
            title=title,
            alt_txt=title,
        )
        await _call(request=request)

    @override
    async def set_status(self, token: str, channel: str, thread_ts: str, status: str) -> None:
        request = self.client.assistant_threads_setStatus(
            token=token, channel_id=channel, thread_ts=thread_ts, status=status
        )
        await _call(request=request)

    @override
    async def add_reaction(self, token: str, channel: str, ts: str, name: str) -> None:
        await _call(request=self.client.reactions_add(token=token, channel=channel, timestamp=ts, name=name))

    @override
    async def read_history(self, token: str, channel: str) -> None:
        await _call(request=self.client.conversations_history(token=token, channel=channel, limit=1))

    @override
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


async def _call(request: Awaitable[AsyncSlackResponse]) -> object:
    try:
        response = await request
    except SlackApiError as error:
        raise SlackApiCallError(reason=_describe_error(data=error.response.data)) from error
    except (SlackClientError, ClientError, TimeoutError) as error:
        raise SlackApiCallError(reason=str(error) or type(error).__name__) from error

    return response.data


def _parse[
    Parsed: SlackTokenRotation
    | SlackAppCreation
    | SlackManifestUpdate
    | SlackInstallation
    | SlackPostedMessage
    | SlackMemberDetail
    | SlackReplies
](schema: type[Parsed], data: object) -> Parsed:
    try:
        return schema.model_validate(data)
    except ValidationError as error:
        raise SlackApiCallError(reason=f"Slack returned an unexpected response: {error}") from error


def _describe_error(data: object) -> str:
    try:
        detail = SlackErrorDetail.model_validate(data)
    except ValidationError:
        return "Slack returned an error"

    messages = [
        f"{item.message} ({item.pointer})" if item.pointer is not None else item.message
        for item in detail.errors
    ]
    return f"{detail.error}: {'; '.join(messages)}" if messages else detail.error
