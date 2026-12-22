import logging
from pathlib import PurePosixPath

import anyio

from tanuki.errors.workspace import WorkspaceFileError
from tanuki.lib.engine.events import EventSink
from tanuki.models.bot import Bot
from tanuki.plugins.integrations.slack.api import SlackApiService
from tanuki.plugins.integrations.slack.errors import (
    SlackApiCallError,
    SlackFileError,
    SlackTargetError,
    SlackUploadUnconfirmedError,
)
from tanuki.plugins.integrations.slack.events import (
    SlackAttachment,
    SlackFileShared,
    SlackMessageReceived,
)
from tanuki.plugins.integrations.slack.files import (
    FILE_LIMIT,
    download_url,
    pending_attachments,
    safe_name,
    skip_reason,
)
from tanuki.plugins.integrations.slack.installations import SlackInstallations
from tanuki.plugins.integrations.slack.schema import (
    SlackFileCreate,
    SlackFileSharedDetail,
    SlackUnsavedFile,
)
from tanuki.proto import WorkspaceFiles
from tanuki.schema.events.base import Event

ATTACHMENT_TIMEOUT = 90
UPLOAD_TIMEOUT = 120
HIDDEN_FILE = "Slack wouldn't share the file's details"
NO_LINK = "Slack didn't include a download link"
DOWNLOAD_FAILED = "Slack wouldn't hand the file over"
WRITE_FAILED = "it couldn't be written to your workspace"
TOO_SLOW = "saving it took too long"

logger = logging.getLogger(__name__)


class SlackTransfers:
    def __init__(
        self,
        *,
        api: SlackApiService,
        installations: SlackInstallations,
        events: EventSink,
    ) -> None:
        self.api = api
        self.installations = installations
        self.events = events

    async def save(
        self, bot: Bot, message: SlackMessageReceived, workspace: WorkspaceFiles
    ) -> list[SlackUnsavedFile]:
        pending = pending_attachments(files=message.files)

        if not pending:
            return []

        slack_app = await self.installations.require(bot_id=bot.id, team_id=message.team_id)
        token = self.installations.token(slack_app=slack_app)
        unsaved: list[SlackUnsavedFile] = []
        finished: set[int] = set()

        with anyio.move_on_after(ATTACHMENT_TIMEOUT):
            for number, attachment in pending:
                reason = await self._save_attachment(token=token, attachment=attachment, workspace=workspace)

                if reason is not None:
                    logger.warning(
                        "slack attachment not saved",
                        extra={"app_id": slack_app.app_id, "file_id": attachment.file_id, "reason": reason},
                    )
                    unsaved.append(SlackUnsavedFile(number=number, reason=reason))

                finished.add(number)

        unsaved.extend(
            SlackUnsavedFile(number=number, reason=TOO_SLOW)
            for number, _ in pending
            if number not in finished
        )
        return unsaved

    async def share(
        self, bot: Bot, origin: Event | None, workspace: WorkspaceFiles, upload: SlackFileCreate
    ) -> SlackFileSharedDetail:
        if not isinstance(origin, SlackMessageReceived):
            raise SlackTargetError(
                reason="files can only be shared in the Slack conversation you're answering"
            )

        slack_app = await self.installations.require(bot_id=bot.id, team_id=origin.team_id)
        data = await workspace.read(path=upload.path, limit=FILE_LIMIT)
        name = PurePosixPath(upload.path.replace("\\", "/")).name

        try:
            with anyio.fail_after(UPLOAD_TIMEOUT):
                uploaded = await self.api.upload_file(
                    token=self.installations.token(slack_app=slack_app),
                    channel=origin.channel_id,
                    thread_ts=origin.thread_root,
                    content=data,
                    filename=name,
                    title=upload.title or name,
                    comment=upload.text,
                )
        except SlackApiCallError as error:
            raise SlackFileError(reason=f"Slack refused the upload: {error.reason}") from error
        except TimeoutError as error:
            raise SlackFileError(
                reason=f"Slack didn't finish the upload within {UPLOAD_TIMEOUT} seconds; check the "
                "conversation before sending it again, since it may still appear"
            ) from error
        except SlackUploadUnconfirmedError as error:
            raise SlackFileError(
                reason=f"the connection to Slack failed during the upload ({error.reason}); check the "
                "conversation before sending it again, since it may still appear"
            ) from error

        await self.events.emit(
            event=SlackFileShared(
                bot_id=bot.id,
                team_id=origin.team_id,
                channel_id=origin.channel_id,
                thread_ts=origin.thread_root,
                file_id=uploaded.id,
                name=name,
                size=len(data),
            )
        )
        return SlackFileSharedDetail(
            file_id=uploaded.id,
            name=name,
            size=len(data),
            channel_id=origin.channel_id,
            thread_ts=origin.thread_root,
        )

    async def _save_attachment(
        self, token: str, attachment: SlackAttachment, workspace: WorkspaceFiles
    ) -> str | None:
        url, path, reason = await self._attachment_source(token=token, attachment=attachment)

        if reason is not None:
            return reason

        if url is None or path is None:
            return NO_LINK

        try:
            data = await self.api.download_file(token=token, url=url, limit=FILE_LIMIT)
        except SlackApiCallError:
            return DOWNLOAD_FAILED

        try:
            await workspace.write(path=path, data=data)
        except WorkspaceFileError:
            return WRITE_FAILED

        return None

    async def _attachment_source(
        self, token: str, attachment: SlackAttachment
    ) -> tuple[str | None, str | None, str | None]:
        if not attachment.lookup:
            return attachment.url, attachment.path, None

        try:
            file = await self.api.read_file_info(token=token, file_id=attachment.file_id)
        except SlackApiCallError:
            return None, None, HIDDEN_FILE

        return download_url(file=file), f"{attachment.path}/{safe_name(file=file)}", skip_reason(file=file)
