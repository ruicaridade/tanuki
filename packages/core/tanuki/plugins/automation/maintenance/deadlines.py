from datetime import datetime, timedelta
from uuid import UUID, uuid7

from tanuki.lib.clock import utc_now
from tanuki.lib.engine.hooks import HookContext
from tanuki.models.subscription import Subscription
from tanuki.plugins.automation.maintenance.events import ScheduleCheckRequested
from tanuki.plugins.automation.schedules.events import ScheduleTriggered
from tanuki.plugins.automation.schedules.schema import ScheduleTiming
from tanuki.queries.subscription import find_subscription, list_active_subscriptions
from tanuki.schema.workflow import RUN_GRACE


async def _schedule(context: HookContext, subscription: Subscription, after: datetime) -> None:
    if subscription.created_by_user_id is None:
        return
    timing = ScheduleTiming.from_filter(event_filter=subscription.filter)
    at = timing.next_after(after=after)
    if at <= after or (subscription.expires_at and at >= subscription.expires_at):
        return

    await context.events.emit(
        event=ScheduleCheckRequested(
            key=f"{ScheduleCheckRequested.type}:{subscription.id}:{at.isoformat()}",
            correlation_id=uuid7(),
            subscription_id=subscription.id,
            at=at,
        ),
        delay=max(timedelta(), at + RUN_GRACE - utc_now()),
    )


async def arm(context: HookContext, subscription_id: UUID, previous: datetime | None = None) -> None:
    subscription = await find_subscription(db=context.db, subscription_id=subscription_id)
    if not subscription or subscription.event_type != ScheduleTriggered.type:
        return

    after = max(previous, utc_now() - RUN_GRACE) if previous else subscription.created_at
    await _schedule(context=context, subscription=subscription, after=after)


async def restore(context: HookContext) -> None:
    now = utc_now()
    for subscription in await list_active_subscriptions(
        db=context.db, event_type=ScheduleTriggered.type, now=now
    ):
        await _schedule(
            context=context, subscription=subscription, after=max(subscription.created_at, now - RUN_GRACE)
        )
