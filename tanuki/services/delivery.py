import asyncio
import hashlib
import logging
from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from datetime import timedelta
from typing import override
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.base import TanukiError
from tanuki.errors.bot import BotNotReadyError
from tanuki.errors.slack import SlackApiCallError
from tanuki.lib.clock import utc_now
from tanuki.lib.prompts import SLACK_MESSAGE_TEMPLATE, render
from tanuki.models.event import Delivery
from tanuki.proto.bot import BotEventConversationProtocol
from tanuki.proto.event import DeliveryRunProtocol
from tanuki.proto.slack import SlackMessengerProtocol
from tanuki.queries import event as deliveries
from tanuki.queries import lock as locks
from tanuki.schema.delivery import DeliveryStatus, EventReply
from tanuki.schema.events.slack import SlackMessageEvent

CLAIM_LOCK_KEY = 7434003
LEASE = timedelta(minutes=15)
RETRY_DELAYS = (timedelta(seconds=30), timedelta(minutes=2), timedelta(minutes=10))
MAX_ATTEMPTS = len(RETRY_DELAYS) + 1
TYPING_REFRESH = timedelta(seconds=90)
FAILURE_REPLY = "Sorry, I couldn't answer that. Something went wrong on my side."

logger = logging.getLogger(__name__)


class DeliveryService(DeliveryRunProtocol):
    def __init__(
        self,
        db: AsyncSession,
        conversation: BotEventConversationProtocol,
        messenger: SlackMessengerProtocol,
        bot_limit: int,
    ) -> None:
        self.db = db
        self.conversation = conversation
        self.messenger = messenger
        self.bot_limit = bot_limit

    @override
    async def claim_delivery(self) -> UUID | None:
        await locks.create_transaction_lock(db=self.db, key=CLAIM_LOCK_KEY)
        now = utc_now()
        claimable = await deliveries.list_claimable_deliveries(
            db=self.db, now=now, bot_limit=self.bot_limit, limit=1
        )

        if not claimable:
            return None

        delivery = claimable[0]
        await deliveries.update_delivery_claim(
            db=self.db, delivery=delivery, lease_expires_at=now + LEASE, attempts=delivery.attempts + 1
        )
        return delivery.id

    @override
    async def run_delivery(self, delivery_id: UUID) -> None:
        delivery = await deliveries.get_delivery(db=self.db, delivery_id=delivery_id)

        if delivery.attempts > MAX_ATTEMPTS:
            await self._finish(
                delivery=delivery, status=DeliveryStatus.FAILED, failure_reason="out of attempts"
            )
            return

        await self._answer_slack(delivery=delivery, message=delivery.event.payload)

    async def _answer_slack(self, delivery: Delivery, message: SlackMessageEvent) -> None:
        try:
            async with self._typing(delivery=delivery, message=message):
                reply = await self.conversation.answer_event(
                    bot=delivery.bot,
                    session_id=_session_id(delivery=delivery),
                    text=await self._prompt(delivery=delivery, message=message),
                )
        except BotNotReadyError as error:
            await self._retry(delivery=delivery, message=message, reason=error.detail)
            return
        except TanukiError as error:
            logger.warning("delivery turn failed", extra={"delivery": str(delivery.id), "reason": str(error)})
            await self._retry(delivery=delivery, message=message, reason=str(error))
            return

        await self._post(delivery=delivery, message=message, reply=reply)

    @asynccontextmanager
    async def _typing(self, delivery: Delivery, message: SlackMessageEvent) -> AsyncGenerator[None]:
        thread_root = message.thread_root

        if thread_root is None:
            yield
            return

        keepalive = asyncio.create_task(
            self._keep_typing(delivery=delivery, channel=message.channel_id, thread_ts=thread_root)
        )

        try:
            yield
        finally:
            keepalive.cancel()
            await self.messenger.clear_typing(
                slack_app=delivery.slack_app, channel=message.channel_id, thread_ts=thread_root
            )

    async def _keep_typing(self, delivery: Delivery, channel: str, thread_ts: str) -> None:
        while True:
            await self.messenger.show_typing(
                slack_app=delivery.slack_app, channel=channel, thread_ts=thread_ts
            )
            await asyncio.sleep(TYPING_REFRESH.total_seconds())

    async def _post(self, delivery: Delivery, message: SlackMessageEvent, reply: EventReply) -> None:
        if reply.silent or not reply.text.strip():
            await self._finish(delivery=delivery, status=DeliveryStatus.SILENT)
            return

        try:
            reply_ts = await self.messenger.post_reply(
                slack_app=delivery.slack_app,
                channel=message.channel_id,
                thread_ts=message.thread_root,
                text=reply.text,
            )
        except SlackApiCallError as error:
            await self._finish(delivery=delivery, status=DeliveryStatus.FAILED, failure_reason=error.reason)
            return

        await self._finish(delivery=delivery, status=DeliveryStatus.ANSWERED, reply_ts=reply_ts)

    async def _prompt(self, delivery: Delivery, message: SlackMessageEvent) -> str:
        thread = []
        joined = await deliveries.exists_finished_conversation_delivery(
            db=self.db, bot_id=delivery.bot_id, conversation_key=delivery.conversation_key
        )

        if message.thread_ts is not None and not joined:
            thread = await self.messenger.read_thread(
                slack_app=delivery.slack_app,
                channel=message.channel_id,
                thread_ts=message.thread_ts,
                before_ts=message.ts,
            )

        return render(
            template=SLACK_MESSAGE_TEMPLATE,
            message=message,
            reason=delivery.reason.value,
            bot_user_id=delivery.slack_app.bot_user_id,
            thread=thread,
        )

    async def _retry(self, delivery: Delivery, message: SlackMessageEvent, reason: str) -> None:
        if delivery.attempts < MAX_ATTEMPTS:
            await deliveries.update_delivery_retry(
                db=self.db,
                delivery=delivery,
                available_at=utc_now() + RETRY_DELAYS[delivery.attempts - 1],
                failure_reason=reason,
            )
            return

        await self._finish(delivery=delivery, status=DeliveryStatus.FAILED, failure_reason=reason)

        try:
            await self.messenger.post_reply(
                slack_app=delivery.slack_app,
                channel=message.channel_id,
                thread_ts=message.thread_root,
                text=FAILURE_REPLY,
            )
        except SlackApiCallError as error:
            logger.warning(
                "failure reply failed", extra={"delivery": str(delivery.id), "reason": error.reason}
            )

    async def _finish(
        self,
        delivery: Delivery,
        status: DeliveryStatus,
        reply_ts: str | None = None,
        failure_reason: str | None = None,
    ) -> None:
        await deliveries.update_delivery_result(
            db=self.db, delivery=delivery, status=status, reply_ts=reply_ts, failure_reason=failure_reason
        )


def _session_id(delivery: Delivery) -> str:
    digest = hashlib.sha256(delivery.conversation_key.encode()).hexdigest()[:24]
    return f"slack-{delivery.bot_id.hex}-{digest}"
