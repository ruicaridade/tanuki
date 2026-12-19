from collections.abc import AsyncGenerator
from contextlib import AbstractAsyncContextManager, asynccontextmanager
from typing import ClassVar, override
from zoneinfo import ZoneInfo

from fastapi import APIRouter
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.clock import utc_now
from tanuki.lib.events import EventSink
from tanuki.lib.hooks import HookContext, Schedule, hook
from tanuki.lib.injection import inject
from tanuki.lib.plugin import Observer, PluginTurn, TurnSource
from tanuki.models.bot import Bot
from tanuki.plugins.automation.schedules import watchdog
from tanuki.plugins.automation.schedules.dependencies import SchedulesDep, get_schedules
from tanuki.plugins.automation.schedules.events import (
    ScheduleCheckRequested,
    ScheduleTriggered,
    TimerReviewRequested,
    WakeRequested,
)
from tanuki.plugins.automation.schedules.proto import WorkflowScheduleProtocol
from tanuki.plugins.automation.schedules.router import router
from tanuki.plugins.automation.schedules.schema import SCHEDULE_PREFIX, ScheduleTiming, bot_prefix
from tanuki.plugins.automation.schedules.tools import ScheduleTool
from tanuki.schema.access import TurnInitiator
from tanuki.schema.events.base import Event
from tanuki.schema.events.bot import BotDeleted, BotSubscriptionCreated, BotSubscriptionDeleted
from tanuki.schema.events.tanuki import ScheduleFired, TanukiStarted
from tanuki.schema.subscription import SubscriptionCreate
from tanuki.schema.turn import TurnInput
from tanuki.tools.base import ToolContext


class SchedulesPlugin(Observer, TurnSource):
    permissions = ScheduleTool.permissions
    show_instructions_to_editors: ClassVar[bool] = True
    name: ClassVar[str] = "schedules"
    events: ClassVar[tuple[type[Event], ...]] = (
        ScheduleTriggered,
        WakeRequested,
        ScheduleCheckRequested,
        TimerReviewRequested,
    )
    supports_origin_delivery: ClassVar[bool] = False
    supports_external_delivery: ClassVar[bool] = True

    def _schedules(self, db: AsyncSession) -> AbstractAsyncContextManager[WorkflowScheduleProtocol]:
        events = EventSink(db=db, store=self.runtime.event_store)
        return inject(provider=get_schedules, runtime=self.runtime, events=events)

    @override
    async def load_schedules(self, db: AsyncSession) -> list[Schedule]:
        async with self._schedules(db=db) as schedules:
            return await schedules.list_schedules()

    @override
    def routers(self) -> list[APIRouter]:
        return [router]

    @asynccontextmanager
    @override
    async def turn(self, db: AsyncSession, context: ToolContext) -> AsyncGenerator[PluginTurn]:
        async with inject(provider=get_schedules, runtime=self.runtime, events=context.events) as schedules:
            yield PluginTurn(tools=[ScheduleTool(schedules=schedules)])

    @override
    async def can_observe(self, db: AsyncSession, bot: Bot, draft: SubscriptionCreate) -> str | None:
        try:
            timing = ScheduleTiming.from_filter(event_filter=draft.filter)
        except ValueError:
            return "use equals for run_at with an offset or a five-field cron and optional IANA timezone"

        if timing.run_at is not None and timing.run_at <= utc_now():
            return "choose a future run_at"

        if draft.expires_at is not None and (
            draft.expires_at.tzinfo is None or draft.expires_at <= timing.next_after(after=utc_now())
        ):
            return "set an expiry with a time zone after the first scheduled run"

        return None

    @hook(
        BotSubscriptionCreated,
        name="start",
        when=lambda event: event.event_type == ScheduleTriggered.type,
        partition=lambda event: bot_prefix(bot_id=event.bot_id),
    )
    async def start(
        self, event: BotSubscriptionCreated, context: HookContext, schedules: SchedulesDep
    ) -> None:
        await schedules.start(bot_id=event.bot_id, subscription_id=event.subscription_id)

    @hook(BotSubscriptionCreated, name="watch", when=lambda event: event.event_type == ScheduleTriggered.type)
    async def watch(self, event: BotSubscriptionCreated, context: HookContext) -> None:
        if "workflows" in self.runtime.plugin_registry.plugins:
            await watchdog.arm(context=context, subscription_id=event.subscription_id)

    @hook(TanukiStarted, name="restore_checks")
    async def restore_checks(self, event: TanukiStarted, context: HookContext) -> None:
        if "workflows" in self.runtime.plugin_registry.plugins:
            await watchdog.restore(context=context)

    @hook(ScheduleCheckRequested, name="watch_next")
    async def watch_next(self, event: ScheduleCheckRequested, context: HookContext) -> None:
        if "workflows" in self.runtime.plugin_registry.plugins:
            await watchdog.arm(context=context, subscription_id=event.subscription_id, previous=event.at)

    @hook(WakeRequested, name="wake")
    async def wake(self, event: WakeRequested, context: HookContext, schedules: SchedulesDep) -> None:
        await schedules.wake(subscription_id=event.subscription_id, at=event.at)

    @hook(
        BotSubscriptionDeleted,
        name="stop",
        when=lambda event: event.event_type == ScheduleTriggered.type,
        partition=lambda event: bot_prefix(bot_id=event.bot_id),
    )
    async def stop(
        self, event: BotSubscriptionDeleted, context: HookContext, schedules: SchedulesDep
    ) -> None:
        await schedules.sync_bot(bot_id=event.bot_id)

    @hook(BotDeleted, name="remove_bot", partition=lambda event: bot_prefix(bot_id=event.bot_id))
    async def remove_bot(self, event: BotDeleted, context: HookContext, schedules: SchedulesDep) -> None:
        await schedules.sync_bot(bot_id=event.bot_id)

    @hook(ScheduleFired, name="fire", when=lambda event: event.name.startswith(SCHEDULE_PREFIX))
    async def fire(self, event: ScheduleFired, context: HookContext, schedules: SchedulesDep) -> None:
        await schedules.fire(name=event.name, at=event.at)

    @override
    async def initiator(self, db: AsyncSession, event: Event) -> TurnInitiator | None:
        return None

    @override
    async def compose_turn(self, db: AsyncSession, event: Event, bot: Bot) -> TurnInput | None:
        if not isinstance(event, ScheduleTriggered):
            return None

        async with self._schedules(db=db) as schedules:
            if not await schedules.can_run(bot=bot, subscription_id=event.subscription_id):
                return None

        local = event.at.astimezone(ZoneInfo(event.timezone))
        trigger = "Manual run" if event.manual else "Scheduled run"
        return TurnInput(
            context=f"{trigger} for {local.isoformat()} ({event.timezone}).",
            text="Carry out the saved subscription instruction now.",
            steerable=False,
        )
