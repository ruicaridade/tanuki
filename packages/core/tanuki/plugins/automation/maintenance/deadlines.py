from datetime import datetime, timedelta
from uuid import UUID, uuid7

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.clock import utc_now
from tanuki.lib.engine.events import EventSink
from tanuki.models.subscription import Subscription
from tanuki.plugins.automation.maintenance.events import RunCheckRequested, ScheduleCheckRequested
from tanuki.plugins.automation.schedules.events import ScheduleTriggered
from tanuki.plugins.automation.schedules.schema import ScheduleTiming
from tanuki.plugins.automation.workflows.revisions import WorkflowRevisions
from tanuki.queries.subscription import find_subscription, list_active_subscriptions
from tanuki.schema.events.base import Conversational, Event
from tanuki.schema.events.bot import BotTurnRequested
from tanuki.schema.workflow import RUN_GRACE, TimedTrigger


class Deadlines:
    def __init__(self, *, db: AsyncSession, sink: EventSink, revisions: WorkflowRevisions) -> None:
        self.db = db
        self.sink = sink
        self.revisions = revisions

    async def arm(self, subscription_id: UUID, previous: datetime | None = None) -> None:
        subscription = await find_subscription(db=self.db, subscription_id=subscription_id)
        if not subscription or subscription.event_type != ScheduleTriggered.type:
            return

        after = max(previous, utc_now() - RUN_GRACE) if previous else subscription.created_at
        await self._expect_next(subscription=subscription, after=after)

    async def restore(self) -> None:
        now = utc_now()
        for subscription in await list_active_subscriptions(
            db=self.db, event_type=ScheduleTriggered.type, now=now
        ):
            await self._expect_next(
                subscription=subscription, after=max(subscription.created_at, now - RUN_GRACE)
            )

    async def watch_turn(self, event: BotTurnRequested) -> None:
        workflow = (
            await self.revisions.find(workflow_id=event.subscription_id) if event.subscription_id else None
        )
        if workflow is None or workflow.graph is None:
            return

        origin = await self.sink.store.get_event(db=self.db, event_id=event.origin_event_id)
        if isinstance(origin, Conversational) and not isinstance(origin, TimedTrigger):
            await self.watch_run(workflow_id=workflow.id, origin=origin, request_id=event.id)

    async def watch_run(self, workflow_id: UUID, origin: Event, request_id: UUID | None = None) -> None:
        await self.sink.emit(
            event=RunCheckRequested(
                key=f"{RunCheckRequested.type}:{workflow_id}:{origin.id}",
                workflow_id=workflow_id,
                run_id=origin.id,
                request_id=request_id,
            ),
            delay=max(timedelta(), origin.occurred_at + RUN_GRACE - utc_now()),
        )

    async def _expect_next(self, subscription: Subscription, after: datetime) -> None:
        if subscription.created_by_user_id is None:
            return

        timing = ScheduleTiming.from_filter(event_filter=subscription.filter)
        at = timing.next_after(after=after)
        if at <= after or (subscription.expires_at and at >= subscription.expires_at):
            return

        await self.sink.emit(
            event=ScheduleCheckRequested(
                key=f"{ScheduleCheckRequested.type}:{subscription.id}:{at.isoformat()}",
                correlation_id=uuid7(),
                subscription_id=subscription.id,
                at=at,
            ),
            delay=max(timedelta(), at + RUN_GRACE - utc_now()),
        )
