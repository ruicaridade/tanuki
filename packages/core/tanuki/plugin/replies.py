from abc import ABC, abstractmethod
from contextlib import AbstractAsyncContextManager
from typing import TYPE_CHECKING, ClassVar, override

from tanuki.errors.hook import HookDefinitionError, ReplyOriginError
from tanuki.lib.engine.hooks import Hook, HookContext, HookDeclaration, Trigger
from tanuki.plugin.base import Plugin
from tanuki.proto import ReplyProtocol
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import (
    BotTurnCompleted,
    BotTurnEvent,
    BotTurnFailed,
    BotTurnSkipped,
    TurnDelivery,
    TurnSkipReason,
)
from tanuki.schema.workflow import WorkflowReceiptMixin

if TYPE_CHECKING:
    pass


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
        ]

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
                case BotTurnSkipped(reason=TurnSkipReason.ACCESS_DENIED):
                    await replies.refuse_access(turn=event, origin=origin)
                case BotTurnSkipped(reason=TurnSkipReason.HOP_LIMIT):
                    await replies.mark_hop_limit(turn=event, origin=origin)
