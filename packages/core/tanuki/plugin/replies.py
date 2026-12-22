from abc import ABC, abstractmethod
from contextlib import AbstractAsyncContextManager
from datetime import timedelta
from typing import ClassVar, override

from tanuki.errors.hook import HookDefinitionError, ReplyOriginError
from tanuki.lib.engine.hooks import Hook, HookContext, HookDeclaration, Trigger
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

REPLY_HOOKS = ("post_reply", "apologise")
REPORT_DELAY = timedelta(minutes=1)


class ReplyChannel[Origin: Event](Plugin, ABC):
    reply_origin: type[Origin]
    reply_receipt: ClassVar[type[WorkflowReceiptMixin] | None] = None

    @abstractmethod
    def replies(self, context: HookContext) -> AbstractAsyncContextManager[ReplyProtocol[Origin]]: ...

    @override
    def declarations(self) -> list[HookDeclaration]:
        return [
            *super().declarations(),
            self._reply(name="post_reply", outcome=BotTurnCompleted),
            self._reply(name="apologise", outcome=BotTurnFailed),
            self._reply(name="refuse_access", outcome=BotTurnSkipped, reason=TurnSkipReason.ACCESS_DENIED),
            self._reply(
                name="mark_hop_limit",
                outcome=BotTurnSkipped,
                reason=TurnSkipReason.HOP_LIMIT,
                external_write=False,
            ),
            HookDeclaration(
                trigger=Trigger(event_type=HookFailed, when=self.lost_reply),
                hook=Hook(name=f"{self.name}.record_lost_reply", run=self._record_lost_reply),
            ),
            self._reply(name="report_undelivered", outcome=BotReplyFailed),
        ]

    def lost_reply(self, event: Event) -> bool:
        return isinstance(event, HookFailed) and event.hook in {f"{self.name}.{name}" for name in REPLY_HOOKS}

    def answers(self, event: Event) -> bool:
        return (
            isinstance(event, BotTurnEvent)
            and event.origin_plugin == self.name
            and event.delivery is TurnDelivery.ORIGIN
        )

    def _reply(
        self,
        *,
        name: str,
        outcome: type[BotTurnEvent],
        reason: TurnSkipReason | None = None,
        external_write: bool = True,
    ) -> HookDeclaration:
        def answered(event: Event) -> bool:
            return self.answers(event=event) and (
                reason is None or (isinstance(event, BotTurnSkipped) and event.reason is reason)
            )

        return HookDeclaration(
            trigger=Trigger(event_type=outcome, when=answered),
            hook=Hook(name=f"{self.name}.{name}", run=self._deliver, external_write=external_write),
        )

    async def _record_lost_reply(self, event: Event, context: HookContext) -> None:
        if not isinstance(event, HookFailed):
            raise HookDefinitionError(f"{event.type} isn't a failed hook")

        turn = await context.store.get_event(db=context.db, event_id=event.event_id)

        if not isinstance(turn, BotTurnEvent) or (isinstance(turn, BotTurnCompleted) and turn.silent):
            return

        await context.events.emit(
            event=turn.undelivered(uncertain=event.operation_id is not None), delay=REPORT_DELAY
        )

    async def _deliver(self, event: Event, context: HookContext) -> None:
        if not isinstance(event, BotTurnEvent):
            raise HookDefinitionError(f"{event.type} isn't a turn outcome")

        origin = await context.store.get_event(db=context.db, event_id=event.origin_event_id)
        if not isinstance(origin, self.reply_origin):
            raise ReplyOriginError(origin_event_id=event.origin_event_id)

        async with self.replies(context=context) as replies:
            match event:
                case BotTurnCompleted():
                    await replies.post_reply(turn=event, origin=origin)
                case BotTurnFailed():
                    await replies.apologise(turn=event, origin=origin)
                case BotReplyFailed():
                    await replies.report_undelivered(turn=event, origin=origin)
                case BotTurnSkipped(reason=TurnSkipReason.ACCESS_DENIED):
                    await replies.refuse_access(turn=event, origin=origin)
                case BotTurnSkipped(reason=TurnSkipReason.HOP_LIMIT):
                    await replies.mark_hop_limit(turn=event, origin=origin)
