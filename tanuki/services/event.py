import logging
from typing import override

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.models.slack import SlackApp
from tanuki.proto.event import EventIntakeProtocol
from tanuki.queries import event as events
from tanuki.queries import slack
from tanuki.schema.delivery import DeliveryReason
from tanuki.schema.events.slack import DIRECT_CHANNEL, SlackMessageEvent
from tanuki.schema.slack import SlackEventCallback

MENTION_EVENT = "app_mention"
MESSAGE_EVENT = "message"
MESSAGE_SUBTYPES = (None, "thread_broadcast", "file_share")
MAX_BOT_EXCHANGES = 4

logger = logging.getLogger(__name__)


class EventService(EventIntakeProtocol):
    def __init__(self, db: AsyncSession) -> None:
        self.db = db

    @override
    async def record_slack_event(self, callback: SlackEventCallback) -> None:
        body = callback.event

        if body.type not in (MENTION_EVENT, MESSAGE_EVENT) or body.subtype not in MESSAGE_SUBTYPES:
            return

        if body.ts is None or body.channel is None:
            return

        if not await slack.exists_slack_app_for_app_id(db=self.db, app_id=callback.api_app_id):
            return

        slack_app = await slack.get_slack_app_for_app_id(db=self.db, app_id=callback.api_app_id)

        if slack_app.bot_user_id is None or body.user == slack_app.bot_user_id:
            return

        message = SlackMessageEvent(
            team_id=callback.team_id,
            channel_id=body.channel,
            channel_type=body.channel_type,
            ts=body.ts,
            thread_ts=body.thread_ts,
            user_id=body.user,
            author_is_bot=body.bot_id is not None or await self._is_tanuki_bot(user_id=body.user),
            text=body.text,
        )
        await events.create_event(db=self.db, key=message.key, payload=message)
        record = await events.get_event_for_key(db=self.db, key=message.key)
        reason = await self._reason(slack_app=slack_app, event_type=body.type, message=message)

        if reason is None:
            return

        if message.author_is_bot and await self._exchange_exhausted(message=message):
            logger.info("bot exchange limit reached", extra={"conversation": message.conversation_key})
            return

        await events.create_delivery(
            db=self.db,
            event=record,
            bot_id=slack_app.bot_id,
            slack_app_id=slack_app.id,
            reason=reason,
            conversation_key=message.conversation_key,
            actor_id=message.actor_id,
            from_bot=message.author_is_bot,
        )

    async def _reason(
        self, slack_app: SlackApp, event_type: str, message: SlackMessageEvent
    ) -> DeliveryReason | None:
        if event_type == MENTION_EVENT:
            return DeliveryReason.MENTION

        if message.author_is_bot:
            return None

        if message.channel_type == DIRECT_CHANNEL:
            return DeliveryReason.DIRECT

        if message.thread_ts is None or f"<@{slack_app.bot_user_id}>" in message.text:
            return None

        joined = await events.exists_conversation_delivery(
            db=self.db, bot_id=slack_app.bot_id, conversation_key=message.conversation_key
        )
        return DeliveryReason.THREAD if joined else None

    async def _is_tanuki_bot(self, user_id: str | None) -> bool:
        return user_id is not None and await slack.exists_slack_app_for_bot_user(
            db=self.db, bot_user_id=user_id
        )

    async def _exchange_exhausted(self, message: SlackMessageEvent) -> bool:
        exchanges = await events.list_bot_authored_deliveries(
            db=self.db, conversation_key=message.conversation_key, limit=MAX_BOT_EXCHANGES
        )
        return len(exchanges) >= MAX_BOT_EXCHANGES
