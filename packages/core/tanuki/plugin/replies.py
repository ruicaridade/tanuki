from abc import ABC, abstractmethod
from collections.abc import AsyncGenerator
from contextlib import AbstractAsyncContextManager, asynccontextmanager
from datetime import timedelta
from typing import ClassVar, final

from tanuki.errors.hook import ReplyOriginError
from tanuki.lib.engine.hooks import HookContext, hook
from tanuki.plugin.base import Plugin
from tanuki.proto import ReplyProtocol
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import (
    BotNoticeFailed,
    BotNoticePosted,
    BotNoticeRequested,
    BotReplyPosted,
    BotTurnCompleted,
    BotTurnEvent,
    BotTurnSkipped,
    TurnDelivery,
    TurnSkipReason,
)
from tanuki.schema.events.tanuki import HookFailed
from tanuki.schema.workflow import WorkflowReceiptMixin

REPORT_DELAY = timedelta(minutes=1)
NOTICE_DELAYS = (timedelta(minutes=10), timedelta(hours=1), timedelta(hours=6), timedelta(days=1))


class ReplyChannel[Origin: Event](Plugin, ABC):
    reply_origin: type[Origin]
    reply_receipt: ClassVar[type[WorkflowReceiptMixin] | None] = None

    @abstractmethod
    def replies(self, context: HookContext) -> AbstractAsyncContextManager[ReplyProtocol[Origin]]: ...

    def answers(self, event: BotTurnEvent) -> bool:
        return event.origin_plugin == self.name and event.delivery is TurnDelivery.ORIGIN

    def lost_reply(self, event: HookFailed) -> bool:
        return event.hook == f"{self.name}.post_reply"

    def hosts(self, event: BotNoticeRequested) -> bool:
        return event.conversation.plugin == self.name

    def lost_notice(self, event: HookFailed) -> bool:
        return event.hook == f"{self.name}.post_notice"

    async def find_origin(self, event: BotTurnEvent, context: HookContext) -> Origin:
        origin = await context.store.get_event(db=context.db, event_id=event.origin_event_id)

        if not isinstance(origin, self.reply_origin):
            raise ReplyOriginError(origin_event_id=event.origin_event_id)

        return origin

    @asynccontextmanager
    async def _conversation(
        self, event: BotTurnEvent, context: HookContext
    ) -> AsyncGenerator[tuple[ReplyProtocol[Origin], Origin]]:
        origin = await self.find_origin(event=event, context=context)

        async with self.replies(context=context) as replies:
            yield replies, origin

    @final
    @hook(BotTurnCompleted, name="post_reply", accepts=answers, external_write=True, silent_failure=True)
    async def post_reply(self, event: BotTurnCompleted, context: HookContext) -> None:
        async with self._conversation(event=event, context=context) as (replies, origin):
            await replies.post_reply(turn=event, origin=origin)

        if not event.silent:
            await context.events.emit(event=BotReplyPosted(bot_id=event.bot_id, plugin=self.name))

    @final
    @hook(BotNoticeRequested, name="post_notice", accepts=hosts, silent_failure=True)
    async def post_notice(self, event: BotNoticeRequested, context: HookContext) -> None:
        origin = context.store.catalog.parse(
            event_type=event.conversation.event_type, payload=event.conversation.payload
        )

        if not isinstance(origin, self.reply_origin):
            raise ReplyOriginError(origin_event_id=origin.id)

        async with self.replies(context=context) as replies:
            await replies.post_notice(notice=event, origin=origin)

        await context.events.emit(event=BotNoticePosted(bot_id=event.bot_id, plugin=self.name))

    @final
    @hook(
        BotTurnSkipped,
        name="refuse_access",
        when=lambda event: event.reason is TurnSkipReason.ACCESS_DENIED,
        accepts=answers,
        external_write=True,
    )
    async def refuse_access(self, event: BotTurnSkipped, context: HookContext) -> None:
        async with self._conversation(event=event, context=context) as (replies, origin):
            told = await replies.refuse_access(turn=event, origin=origin)

        if told:
            await context.events.emit(event=BotNoticePosted(bot_id=event.bot_id, plugin=self.name))

    @final
    @hook(
        BotTurnSkipped,
        name="mark_hop_limit",
        when=lambda event: event.reason is TurnSkipReason.HOP_LIMIT,
        accepts=answers,
        silent_failure=True,
    )
    async def mark_hop_limit(self, event: BotTurnSkipped, context: HookContext) -> None:
        async with self._conversation(event=event, context=context) as (replies, origin):
            await replies.mark_hop_limit(turn=event, origin=origin)

    @final
    @hook(HookFailed, name="record_lost_reply", accepts=lost_reply)
    async def record_lost_reply(self, event: HookFailed, context: HookContext) -> None:
        turn = await context.store.get_event(db=context.db, event_id=event.event_id)

        if not isinstance(turn, BotTurnEvent) or (isinstance(turn, BotTurnCompleted) and turn.silent):
            return

        await context.events.emit(
            event=turn.undelivered(uncertain=event.operation_id is not None), delay=REPORT_DELAY
        )

    @final
    @hook(HookFailed, name="repeat_notice", accepts=lost_notice)
    async def repeat_notice(self, event: HookFailed, context: HookContext) -> None:
        notice = await context.store.get_event(db=context.db, event_id=event.event_id)

        if not isinstance(notice, BotNoticeRequested):
            return

        if notice.repeats == len(NOTICE_DELAYS):
            await context.events.emit(event=BotNoticeFailed(bot_id=notice.bot_id, text=notice.text))
            return

        await context.events.emit(
            event=BotNoticeRequested(
                bot_id=notice.bot_id,
                conversation=notice.conversation,
                text=notice.text,
                repeats=notice.repeats + 1,
            ),
            delay=NOTICE_DELAYS[notice.repeats],
        )
