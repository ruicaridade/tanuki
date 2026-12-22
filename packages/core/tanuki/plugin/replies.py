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
    BotReplyFailed,
    BotTurnCompleted,
    BotTurnEvent,
    BotTurnFailed,
    BotTurnSkipped,
    TurnDelivery,
    TurnSkipReason,
)
from tanuki.schema.events.tanuki import HookFailed
from tanuki.schema.workflow import WorkflowReceiptMixin

REPORT_DELAY = timedelta(minutes=1)


class ReplyChannel[Origin: Event](Plugin, ABC):
    reply_origin: type[Origin]
    reply_receipt: ClassVar[type[WorkflowReceiptMixin] | None] = None

    @abstractmethod
    def replies(self, context: HookContext) -> AbstractAsyncContextManager[ReplyProtocol[Origin]]: ...

    def answers(self, event: BotTurnEvent) -> bool:
        return event.origin_plugin == self.name and event.delivery is TurnDelivery.ORIGIN

    def lost_reply(self, event: HookFailed) -> bool:
        return event.hook in {f"{self.name}.post_reply", f"{self.name}.apologise"}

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
    @hook(BotTurnCompleted, name="post_reply", accepts=answers, external_write=True)
    async def post_reply(self, event: BotTurnCompleted, context: HookContext) -> None:
        async with self._conversation(event=event, context=context) as (replies, origin):
            await replies.post_reply(turn=event, origin=origin)

    @final
    @hook(BotTurnFailed, name="apologise", accepts=answers, external_write=True)
    async def apologise(self, event: BotTurnFailed, context: HookContext) -> None:
        async with self._conversation(event=event, context=context) as (replies, origin):
            await replies.apologise(turn=event, origin=origin)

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
            await replies.refuse_access(turn=event, origin=origin)

    @final
    @hook(
        BotTurnSkipped,
        name="mark_hop_limit",
        when=lambda event: event.reason is TurnSkipReason.HOP_LIMIT,
        accepts=answers,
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
    @hook(BotReplyFailed, name="report_undelivered", accepts=answers, external_write=True)
    async def report_undelivered(self, event: BotReplyFailed, context: HookContext) -> None:
        async with self._conversation(event=event, context=context) as (replies, origin):
            await replies.report_undelivered(turn=event, origin=origin)
