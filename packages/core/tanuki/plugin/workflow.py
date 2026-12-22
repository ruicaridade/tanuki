from abc import ABC, abstractmethod
from typing import TYPE_CHECKING, ClassVar, override
from uuid import UUID

from tanuki.models.bot import Bot
from tanuki.plugin.base import Plugin
from tanuki.schema.events.base import Event
from tanuki.schema.workflow import WorkflowInvocation, WorkflowReceiptMixin

if TYPE_CHECKING:
    from tanuki.lib.engine.events import EventSink


class WorkflowAction(Plugin, ABC):
    action_label: ClassVar[str | None] = None
    title_label: ClassVar[str | None] = None
    target_hint: ClassVar[str]
    delivery_receipt: ClassVar[type[WorkflowReceiptMixin] | None] = None

    @abstractmethod
    async def accepts_target(self, events: EventSink, bot: Bot, target: str, title: str) -> bool: ...

    @abstractmethod
    async def plan_action(
        self, events: EventSink, bot: Bot, target: str, invocation: WorkflowInvocation, source: Event | None
    ) -> Event | None: ...


class WorkflowDestination(WorkflowAction, ABC):
    @override
    async def accepts_target(self, events: EventSink, bot: Bot, target: str, title: str) -> bool:
        request = await self.plan_delivery(
            events=events, bot=bot, target=target, text="Validate destination", source=None
        )
        return request is not None

    @override
    async def plan_action(
        self, events: EventSink, bot: Bot, target: str, invocation: WorkflowInvocation, source: Event | None
    ) -> Event | None:
        return await self.plan_delivery(
            events=events, bot=bot, target=target, text=invocation.text(), source=source
        )

    @abstractmethod
    async def plan_delivery(
        self, events: EventSink, bot: Bot, target: str, text: str, source: Event | None
    ) -> Event | None: ...


class WorkflowMaintainer(Plugin, ABC):
    @abstractmethod
    async def verify(self, events: EventSink, workflow_id: UUID) -> None: ...

    @abstractmethod
    async def forget(self, events: EventSink, workflow_id: UUID) -> None: ...
