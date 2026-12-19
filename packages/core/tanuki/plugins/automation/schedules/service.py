from datetime import UTC, datetime, timedelta
from typing import override
from uuid import UUID, uuid7
from zoneinfo import ZoneInfo

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.subscription import SubscriptionNotFoundError
from tanuki.lib.clock import utc_now
from tanuki.lib.events import EventSink
from tanuki.lib.hooks import Schedule
from tanuki.lib.schedules import CronScheduler
from tanuki.models.bot import Bot
from tanuki.models.subscription import Subscription
from tanuki.plugins.automation.schedules.events import (
    ScheduleTriggered,
    TimerReviewRequested,
    WakeRequested,
    trigger_key,
)
from tanuki.plugins.automation.schedules.proto import WorkflowScheduleProtocol
from tanuki.plugins.automation.schedules.schema import (
    ScheduleCreate,
    ScheduleDetail,
    ScheduleRunDetail,
    ScheduleTiming,
    bot_prefix,
)
from tanuki.proto import BotAccessProtocol, SubscriptionManageProtocol
from tanuki.queries import subscription as queries
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.subscription import SubscriptionOrigin


class WorkflowScheduleService(WorkflowScheduleProtocol):
    def __init__(
        self,
        db: AsyncSession,
        events: EventSink,
        subscriptions: SubscriptionManageProtocol,
        access: BotAccessProtocol,
        scheduler: CronScheduler,
        *,
        review_timers: bool = False,
    ) -> None:
        self.db = db
        self.events = events
        self.subscriptions = subscriptions
        self.access = access
        self.scheduler = scheduler
        self.review_timers = review_timers

    @override
    async def create(
        self,
        bot: Bot,
        draft: ScheduleCreate,
        actor_id: str,
        user_id: UUID | None,
        origin: SubscriptionOrigin = SubscriptionOrigin.USER,
    ) -> ScheduleDetail:
        if self.review_timers and origin == SubscriptionOrigin.BOT and user_id:
            identifier = uuid7()
            await self.events.emit(
                event=TimerReviewRequested(
                    draft_id=identifier, bot_id=bot.id, user_id=user_id, subscription=draft.subscription()
                )
            )
            return ScheduleDetail(
                subscription_id=identifier,
                next_run=draft.next_after(after=utc_now()),
                verification_pending=True,
            )
        subscription = await self.subscriptions.subscribe(
            bot=bot,
            draft=draft.subscription(),
            created_by=actor_id,
            created_by_user_id=user_id,
            origin=origin,
        )
        return ScheduleDetail(
            subscription_id=subscription.id, next_run=draft.next_after(after=subscription.created_at)
        )

    @override
    async def list_schedules(self, bot_id: UUID | None = None) -> list[Schedule]:
        active = await queries.list_active_subscriptions(
            db=self.db, event_type=ScheduleTriggered.type, now=utc_now(), bot_id=bot_id
        )
        schedules: list[Schedule] = []
        for subscription in active:
            timing = ScheduleTiming.from_filter(event_filter=subscription.filter)
            if timing.run_at is not None:
                continue
            schedules.append(
                Schedule(
                    name=f"{bot_prefix(bot_id=subscription.bot_id)}{subscription.id}",
                    cron=timing.dbos_cron,
                    timezone=timing.timezone,
                )
            )
        return schedules

    @override
    async def start(self, bot_id: UUID, subscription_id: UUID) -> None:
        subscription = await self._find(subscription_id=subscription_id)
        if subscription is None:
            return
        timing = ScheduleTiming.from_filter(event_filter=subscription.filter)
        if timing.run_at is None:
            await self.sync_bot(bot_id=bot_id)
            return
        await self.events.emit(
            event=WakeRequested(
                key=f"{WakeRequested.type}:{subscription_id}",
                subscription_id=subscription_id,
                at=timing.run_at,
            ),
            delay=max(timedelta(), timing.run_at - utc_now()),
        )

    @override
    async def wake(self, subscription_id: UUID, at: datetime) -> None:
        subscription = await self._find(subscription_id=subscription_id)
        if subscription is None:
            return
        timing = ScheduleTiming.from_filter(event_filter=subscription.filter)
        if timing.run_at == at:
            await self._trigger(subscription=subscription, timing=timing, at=at.astimezone(UTC), manual=False)

    @override
    async def sync_bot(self, bot_id: UUID) -> None:
        schedules = await self.list_schedules(bot_id=bot_id)
        await self.scheduler.reconcile(schedules=schedules, prefix=bot_prefix(bot_id=bot_id))

    @override
    async def fire(self, name: str, at: datetime) -> None:
        subscription = await self._find(subscription_id=UUID(name.rsplit(":", 1)[-1]))
        if subscription is None:
            await self.scheduler.remove(name=name)
            return

        timing = ScheduleTiming.from_filter(event_filter=subscription.filter)
        if timing.run_at is not None or at.astimezone(ZoneInfo(timing.timezone)).fold:
            return

        await self._trigger(subscription=subscription, timing=timing, at=at.astimezone(UTC), manual=False)

    @override
    async def run_now(self, bot: Bot, subscription_id: UUID) -> ScheduleRunDetail:
        subscription = await self._find(subscription_id=subscription_id)
        if subscription is None or subscription.bot_id != bot.id:
            raise SubscriptionNotFoundError(subscription_id=subscription_id)

        timing = ScheduleTiming.from_filter(event_filter=subscription.filter)
        return await self._trigger(subscription=subscription, timing=timing, at=utc_now(), manual=True)

    @override
    async def can_run(self, bot: Bot, subscription_id: UUID) -> bool:
        subscription = await self._find(subscription_id=subscription_id)
        if subscription is None or subscription.bot_id != bot.id:
            return False

        return await self.access.allows(
            bot=bot, user_id=subscription.created_by_user_id, level=BotAccessLevel.EDIT
        )

    async def _find(self, subscription_id: UUID) -> Subscription | None:
        subscription = await queries.find_subscription(db=self.db, subscription_id=subscription_id)

        if subscription is None or subscription.event_type != ScheduleTriggered.type:
            return None

        if subscription.expires_at is not None and subscription.expires_at <= utc_now():
            return None

        return subscription

    async def _trigger(
        self, subscription: Subscription, timing: ScheduleTiming, at: datetime, manual: bool
    ) -> ScheduleRunDetail:
        original = next(
            (condition.value for condition in subscription.filter.conditions if condition.field == "run_at"),
            None,
        )
        event = ScheduleTriggered(
            direct=subscription.instruction is None,
            run_at=original if isinstance(original, str) else None,
            key=None if manual else trigger_key(subscription_id=subscription.id, at=at),
            subscription_ids=frozenset({subscription.id}),
            cron=timing.cron,
            timezone=timing.timezone,
            at=at,
            manual=manual,
        )
        await self.events.emit(event=event)
        return ScheduleRunDetail(event_id=event.id)
