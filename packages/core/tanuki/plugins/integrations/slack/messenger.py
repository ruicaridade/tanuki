import logging
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.avatars import render_avatar
from tanuki.lib.engine.events import EventSink
from tanuki.models.bot import Bot
from tanuki.plugins.integrations.slack import queries as slack
from tanuki.plugins.integrations.slack.api import SlackApiService
from tanuki.plugins.integrations.slack.errors import (
    SlackApiCallError,
    SlackTargetError,
)
from tanuki.plugins.integrations.slack.events import (
    SlackAvatarPreviewRequested,
    SlackMessagePosted,
    SlackMessageReceived,
    message_key,
)
from tanuki.plugins.integrations.slack.installations import SlackInstallations
from tanuki.schema.avatar import BotAvatar
from tanuki.schema.events.base import Event

TYPING_STATUS = "is typing..."
PREVIEW_SIZE = 512
PREVIEW_FILENAME = "avatar.png"

logger = logging.getLogger(__name__)


class SlackMessenger:
    def __init__(
        self,
        *,
        db: AsyncSession,
        api: SlackApiService,
        installations: SlackInstallations,
        events: EventSink,
    ) -> None:
        self.db = db
        self.api = api
        self.installations = installations
        self.events = events

    async def post_message(
        self,
        *,
        bot_id: UUID,
        team_id: str,
        channel_id: str,
        thread_ts: str | None,
        text: str,
        initiator_user_id: UUID | None = None,
        reply_to_request_id: UUID | None = None,
    ) -> None:
        slack_app = await self.installations.require(bot_id=bot_id, team_id=team_id)
        ts = await self.api.post_message(
            token=self.installations.token(slack_app=slack_app),
            channel=channel_id,
            thread_ts=thread_ts,
            text=text,
        )
        await slack.create_slack_turn_message(
            db=self.db,
            team_id=team_id,
            channel_id=channel_id,
            ts=ts,
            bot_id=bot_id,
            initiator_user_id=initiator_user_id,
            reply_to_request_id=reply_to_request_id,
        )
        await self.events.emit(
            event=SlackMessagePosted(
                key=message_key(
                    event_type=SlackMessagePosted.type, team_id=team_id, channel_id=channel_id, ts=ts
                ),
                bot_id=bot_id,
                team_id=team_id,
                channel_id=channel_id,
                ts=ts,
                thread_ts=thread_ts,
            ),
        )

    async def post_ephemeral(
        self,
        *,
        bot_id: UUID,
        team_id: str,
        channel_id: str,
        user_id: str,
        thread_ts: str | None,
        text: str,
    ) -> None:
        slack_app = await self.installations.find(bot_id=bot_id, team_id=team_id)

        if slack_app is None:
            return

        try:
            await self.api.post_ephemeral(
                token=self.installations.token(slack_app=slack_app),
                channel=channel_id,
                user=user_id,
                thread_ts=thread_ts,
                text=text,
            )
        except SlackApiCallError as error:
            logger.warning(
                "slack ephemeral failed", extra={"app_id": slack_app.app_id, "reason": error.reason}
            )

    async def add_reaction(self, bot_id: UUID, team_id: str, channel_id: str, ts: str, name: str) -> None:
        slack_app = await self.installations.find(bot_id=bot_id, team_id=team_id)

        if slack_app is None:
            return

        try:
            await self.api.add_reaction(
                token=self.installations.token(slack_app=slack_app), channel=channel_id, ts=ts, name=name
            )
        except SlackApiCallError as error:
            logger.warning(
                "slack reaction failed", extra={"app_id": slack_app.app_id, "reason": error.reason}
            )

    async def show_typing(self, bot_id: UUID, team_id: str, channel_id: str, thread_ts: str) -> bool:
        return await self._set_status(
            bot_id=bot_id, team_id=team_id, channel_id=channel_id, thread_ts=thread_ts, status=TYPING_STATUS
        )

    async def clear_typing(self, bot_id: UUID, team_id: str, channel_id: str, thread_ts: str) -> None:
        await self._set_status(
            bot_id=bot_id, team_id=team_id, channel_id=channel_id, thread_ts=thread_ts, status=""
        )

    async def plan_preview(
        self, bot: Bot, avatar: BotAvatar, title: str, origin: Event | None
    ) -> SlackAvatarPreviewRequested:
        if not isinstance(origin, SlackMessageReceived):
            raise SlackTargetError(reason="avatar previews can only be shown in a Slack conversation")

        await self.installations.require(bot_id=bot.id, team_id=origin.team_id)

        return SlackAvatarPreviewRequested(
            bot_id=bot.id,
            team_id=origin.team_id,
            channel_id=origin.channel_id,
            thread_ts=origin.thread_root,
            title=title,
            avatar=avatar,
        )

    async def post_preview(self, request: SlackAvatarPreviewRequested) -> None:
        slack_app = await self.installations.find(bot_id=request.bot_id, team_id=request.team_id)

        if slack_app is None:
            return

        image = await render_avatar(avatar=request.avatar, size=PREVIEW_SIZE)

        try:
            await self.api.upload_file(
                token=self.installations.token(slack_app=slack_app),
                channel=request.channel_id,
                thread_ts=request.thread_ts,
                content=image,
                filename=PREVIEW_FILENAME,
                title=request.title,
                alt_text=request.title,
            )
        except SlackApiCallError as error:
            logger.warning(
                "slack avatar preview failed", extra={"app_id": slack_app.app_id, "reason": error.reason}
            )

    async def _set_status(
        self, bot_id: UUID, team_id: str, channel_id: str, thread_ts: str, status: str
    ) -> bool:
        slack_app = await self.installations.find(bot_id=bot_id, team_id=team_id)

        if slack_app is None:
            return False

        try:
            await self.api.set_status(
                token=self.installations.token(slack_app=slack_app),
                channel=channel_id,
                thread_ts=thread_ts,
                status=status,
            )
        except SlackApiCallError as error:
            logger.warning("slack status failed", extra={"app_id": slack_app.app_id, "reason": error.reason})
            return False

        return True
