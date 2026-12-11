import asyncio
import logging
from collections.abc import Sequence
from datetime import datetime, timedelta
from typing import ClassVar, Final
from uuid import UUID

from dbos import DBOS, AsyncSQLAlchemyDatasource, DBOSClient
from opentelemetry.trace import SpanKind

from tanuki.errors.hook import HookRegistrationError
from tanuki.lib.clock import utc_now
from tanuki.lib.hooks import Hook, HookContext, Schedule
from tanuki.lib.queue import MATCHES, REACT, REACTIONS, SERIAL
from tanuki.lib.runtime import TanukiRuntime
from tanuki.lib.tracing import event_span
from tanuki.schema.events.tanuki import ScheduleFired
from tanuki.services.events import EventSink

APPLICATION = "tanuki"
APPLICATION_VERSION = "tanuki"
SCHEMA = "dbos"
FIRE = "tanuki.fire"
POLL_INTERVAL = 0.5
RETRY_DELAYS = (timedelta(seconds=10), timedelta(minutes=1), timedelta(minutes=5))
LINK_AFTER = timedelta(minutes=1)
DRAIN_TIMEOUT = timedelta(minutes=9)
ISOLATION: Final = "READ COMMITTED"

logger = logging.getLogger(__name__)


def configure(database_url: str) -> DBOSClient:
    DBOS(
        config={
            "name": APPLICATION,
            "system_database_url": database_url,
            "application_version": APPLICATION_VERSION,
        },
    )
    return DBOSClient(system_database_url=database_url, application_name=APPLICATION, lazy=True)


class Execution:
    active: ClassVar[Execution | None] = None

    def __init__(
        self, runtime: TanukiRuntime, datasource: AsyncSQLAlchemyDatasource, concurrency: int
    ) -> None:
        self.runtime = runtime
        self.datasource = datasource
        self.concurrency = concurrency

    @classmethod
    def current(cls) -> Execution:
        if cls.active is None:
            raise HookRegistrationError("execution hasn't started")

        return cls.active

    async def start(self, schedules: Sequence[Schedule]) -> None:
        Execution.active = self
        DBOS.launch()

        await DBOS.register_queue_async(
            name=REACTIONS, worker_concurrency=self.concurrency, polling_interval_sec=POLL_INTERVAL
        )
        for serial in (SERIAL, MATCHES):
            await DBOS.register_queue_async(
                name=serial,
                worker_concurrency=self.concurrency,
                partition_concurrency=1,
                polling_interval_sec=POLL_INTERVAL,
            )
        declared = {schedule.name for schedule in schedules}

        for stale in await DBOS.list_schedules_async(workflow_name=FIRE):
            if stale["schedule_name"] not in declared:
                await DBOS.delete_schedule_async(name=stale["schedule_name"])

        await DBOS.apply_schedules_async(
            [
                {
                    "schedule_name": schedule.name,
                    "workflow_fn": fire,
                    "schedule": schedule.cron,
                    "context": schedule.name,
                }
                for schedule in schedules
            ],
        )

    @staticmethod
    async def stop() -> None:
        await asyncio.to_thread(
            DBOS.destroy, workflow_completion_timeout_sec=int(DRAIN_TIMEOUT.total_seconds())
        )

    async def react(self, event_id: UUID, hook_name: str) -> None:
        found = self.runtime.hooks.resolve(name=hook_name)

        if found is None:
            raise HookRegistrationError(f"no hook is registered as {hook_name!r}")

        for attempt, delay in enumerate(RETRY_DELAYS, start=1):
            try:
                await self._transact(hook=found, event_id=event_id, attempt=attempt, final_attempt=False)
                return
            except Exception:
                logger.exception(
                    "hook failed", extra={"hook": hook_name, "event": str(event_id), "attempt": attempt}
                )

            await DBOS.sleep_async(seconds=delay.total_seconds())

        await self._transact(hook=found, event_id=event_id, attempt=len(RETRY_DELAYS) + 1, final_attempt=True)

    async def fire(self, name: str, at: datetime) -> None:
        await self.datasource.run_tx_step_async(
            {"name": FIRE, "isolation_level": ISOLATION}, self._fire, name=name, at=at
        )

    async def _transact(self, hook: Hook, event_id: UUID, attempt: int, final_attempt: bool) -> None:
        await self.datasource.run_tx_step_async(
            {"name": hook.name, "isolation_level": ISOLATION},
            self._run,
            hook=hook,
            event_id=event_id,
            attempt=attempt,
            final_attempt=final_attempt,
        )

    async def _run(self, hook: Hook, event_id: UUID, attempt: int, final_attempt: bool) -> None:
        db = self.datasource.sql_session()
        store = self.runtime.event_store
        event = await store.get_event(db=db, event_id=event_id)

        if event is None:
            return

        with event_span(
            name=hook.name,
            trace_parent=event.trace_parent,
            linked=attempt > 1 or utc_now() - event.occurred_at > LINK_AFTER,
            kind=SpanKind.CONSUMER,
        ) as span:
            span.set_attribute("tanuki.event.type", event.type)
            span.set_attribute("tanuki.event.id", str(event.id))
            span.set_attribute("tanuki.event.correlation_id", str(event.chain_id))
            span.set_attribute("tanuki.hook.attempt", attempt)

            await hook.run(
                event,
                HookContext(
                    db=db,
                    event=event,
                    final_attempt=final_attempt,
                    store=store,
                    events=EventSink(db=db, store=store, cause=event),
                ),
            )

    async def _fire(self, name: str, at: datetime) -> None:
        fired = ScheduleFired(name=name, at=at, key=f"{ScheduleFired.type}:{name}:{at.isoformat()}")
        await self.runtime.event_store.append(db=self.datasource.sql_session(), events=[fired])


@DBOS.workflow(name=REACT)
async def react(event_id: str, hook: str) -> None:
    await Execution.current().react(event_id=UUID(event_id), hook_name=hook)


@DBOS.workflow(name=FIRE)
async def fire(at: datetime, name: str) -> None:
    await Execution.current().fire(name=name, at=at)
