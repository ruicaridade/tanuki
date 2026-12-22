import asyncio
import logging
from collections.abc import AsyncGenerator, Sequence
from contextlib import asynccontextmanager
from dataclasses import dataclass
from datetime import datetime, timedelta
from typing import ClassVar, Final
from uuid import UUID, uuid4

from dbos import DBOS, AsyncSQLAlchemyDatasource, DBOSClient
from opentelemetry.trace import SpanKind
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.base import PermanentError, UnwrittenError
from tanuki.errors.hook import (
    HookRegistrationError,
    HookWaitingError,
    MissingEventError,
    UncertainOperationError,
)
from tanuki.lib.clock import utc_now
from tanuki.lib.context import TanukiContext
from tanuki.lib.engine.checkpoints import Journal
from tanuki.lib.engine.events import EventSink
from tanuki.lib.engine.hooks import Hook, HookContext, Schedule
from tanuki.lib.engine.queue import MATCHES, PARALLEL, RUN_HOOK, SERIAL
from tanuki.lib.engine.schedules import FIRE
from tanuki.lib.tracing import event_span
from tanuki.queries import checkpoint as checkpoints
from tanuki.queries import event as records
from tanuki.queries.control import find_control
from tanuki.schema.events.control import OperationBlocked
from tanuki.schema.events.tanuki import HookFailed, HookRecovered, ScheduleFired

APPLICATION = "tanuki"
APPLICATION_VERSION = "tanuki"
SCHEMA = "dbos"
POLL_INTERVAL = 0.5
RETRY_DELAYS = (timedelta(seconds=10), timedelta(minutes=1), timedelta(minutes=5))
LINK_AFTER = timedelta(minutes=1)
WAIT_LIMIT = timedelta(days=1)
ISOLATION: Final = "READ COMMITTED"

logger = logging.getLogger(__name__)


def configure(database_url: str) -> DBOSClient:
    DBOS(
        config={
            "name": APPLICATION,
            "system_database_url": database_url,
            "application_version": APPLICATION_VERSION,
            "scheduler_polling_interval_sec": 1.0,
        },
    )
    return DBOSClient(system_database_url=database_url, application_name=APPLICATION, lazy=True)


@dataclass(frozen=True)
class Attempt:
    number: int
    final: bool
    previous_error: str | None = None


class Execution:
    active: ClassVar[Execution | None] = None

    def __init__(
        self, tanuki: TanukiContext, datasource: AsyncSQLAlchemyDatasource, concurrency: int
    ) -> None:
        self.tanuki = tanuki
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

        declared = list(schedules)
        async with self.tanuki.session_factory() as db:
            for plugin in self.tanuki.plugin_registry.plugins.values():
                declared.extend(await plugin.load_schedules(db=db))

        await self.tanuki.scheduler.reconcile(schedules=declared)

        await DBOS.register_queue_async(
            name=PARALLEL, worker_concurrency=self.concurrency, polling_interval_sec=POLL_INTERVAL
        )
        for serial in (SERIAL, MATCHES):
            await DBOS.register_queue_async(
                name=serial,
                worker_concurrency=self.concurrency,
                partition_concurrency=1,
                polling_interval_sec=POLL_INTERVAL,
            )

    @staticmethod
    async def stop(patience: timedelta) -> None:
        try:
            await asyncio.to_thread(
                DBOS.destroy, workflow_completion_timeout_sec=int(patience.total_seconds())
            )
        finally:
            Execution.active = None

    async def run_hook(self, event_id: UUID, hook_name: str) -> None:
        hook = self.tanuki.hooks.resolve(name=hook_name)
        previous_error: str | None = None

        for number, delay in enumerate((*RETRY_DELAYS, None), start=1):
            attempt = Attempt(number=number, final=delay is None, previous_error=previous_error)

            try:
                if hook is not None and hook.checkpointed:
                    await self._resume(hook_name=hook_name, event_id=event_id, attempt=attempt)
                else:
                    await self.datasource.run_tx_step_async(
                        {"name": hook_name, "isolation_level": ISOLATION},
                        self._transact,
                        hook_name=hook_name,
                        event_id=event_id,
                        attempt=attempt,
                    )
                return
            except Exception as error:
                previous_error = type(error).__name__
                logger.exception(
                    "hook failed", extra={"hook": hook_name, "event": str(event_id), "attempt": number}
                )
                if (
                    delay is None
                    or isinstance(error, PermanentError)
                    or (hook is not None and hook.external_write and not isinstance(error, UnwrittenError))
                ):
                    await self.datasource.run_tx_step_async(
                        {"name": "tanuki.fail", "isolation_level": ISOLATION},
                        self._fail,
                        event_id=event_id,
                        hook_name=hook_name,
                        attempts=number,
                        error=previous_error,
                    )
                    return

            await DBOS.sleep_async(seconds=delay.total_seconds())

    async def _resume(self, hook_name: str, event_id: UUID, attempt: Attempt) -> None:
        while True:
            topic = await DBOS.run_step_async(
                {"name": hook_name},
                self._checkpoint,
                hook_name=hook_name,
                event_id=event_id,
                attempt=attempt,
            )
            if topic is None:
                return

            await DBOS.recv_async(topic=topic, timeout_seconds=WAIT_LIMIT.total_seconds())

    async def _fail(self, event_id: UUID, hook_name: str, attempts: int, error: str) -> None:
        db = self.datasource.sql_session()
        store = self.tanuki.event_store
        record = await records.find_event_record(db=db, event_id=event_id)
        chain = event_id if record is None else record.correlation_id
        pending = await records.find_pending_hook(db=db, event_id=event_id, hook=hook_name)
        operation_id = None if pending is None else pending.operation_id
        operation = hook_name if operation_id is not None else None
        hook = self.tanuki.hooks.resolve(name=hook_name)

        if hook is not None and hook.checkpointed:
            uncertain = await checkpoints.find_uncertain_checkpoint(db=db, request_id=event_id)
            if uncertain is not None:
                operation = uncertain.step
                operation_id = uncertain.operation_id

        failure = HookFailed(
            key=f"{HookFailed.type}:{DBOS.workflow_id}",
            event_id=event_id,
            hook=hook_name,
            attempts=attempts,
            error=error,
            operation=operation,
            operation_id=operation_id,
            causation_id=event_id,
            correlation_id=chain,
        )
        await store.append(db=db, events=[failure])
        await records.update_pending_hook_failure(
            db=db, event_id=event_id, hook=hook_name, failure_id=failure.id
        )

    async def fire(self, name: str, at: datetime) -> None:
        await self.datasource.run_tx_step_async(
            {"name": FIRE, "isolation_level": ISOLATION}, self._fire, name=name, at=at
        )

    async def _transact(self, hook_name: str, event_id: UUID, attempt: Attempt) -> None:
        db = self.datasource.sql_session()
        await self._run(db=db, hook_name=hook_name, event_id=event_id, attempt=attempt)

    async def _checkpoint(self, hook_name: str, event_id: UUID, attempt: Attempt) -> str | None:
        async with self.tanuki.session_factory() as db:
            journal = Journal(db=db, request_id=event_id, commit=db.commit)
            await journal.load()
            try:
                await self._run(
                    db=db,
                    hook_name=hook_name,
                    event_id=event_id,
                    attempt=attempt,
                    journal=journal,
                )
            except HookWaitingError as waiting:
                await db.commit()
                return waiting.topic

            await checkpoints.delete_checkpoints(db=db, request_id=event_id)
            await db.commit()
            return None

    async def _run(
        self,
        *,
        db: AsyncSession,
        hook_name: str,
        event_id: UUID,
        attempt: Attempt,
        journal: Journal | None = None,
    ) -> None:
        hook = self.tanuki.hooks.resolve(name=hook_name)
        if hook is None:
            raise HookRegistrationError(f"no hook is registered as {hook_name!r}")

        store = self.tanuki.event_store
        event = await store.get_event(db=db, event_id=event_id)

        if event is None:
            raise MissingEventError(str(event_id))

        events = EventSink(db=db, store=store, cause=event)
        if hook.external_write:
            bot_id = event.acting_bot_id
            if bot_id is not None:
                policy = await find_control(db=db, bot_id=bot_id)
                if policy and policy.paused:
                    await events.emit(event=OperationBlocked(bot_id=bot_id, hook=hook_name))
                    await records.delete_pending_hook(db=db, event_id=event_id, hook=hook_name)
                    return

        with event_span(
            name=hook.name,
            trace_parent=event.trace_parent,
            linked=attempt.number > 1 or utc_now() - event.occurred_at > LINK_AFTER,
            kind=SpanKind.CONSUMER,
        ) as span:
            span.set_attribute("tanuki.event.type", event.type)
            span.set_attribute("tanuki.event.id", str(event.id))
            span.set_attribute("tanuki.event.correlation_id", str(event.chain_id))
            span.set_attribute("tanuki.hook.attempt", attempt.number)

            async with self._reserve(hook=hook, event_id=event_id) as operation_id:
                await hook.run(
                    event,
                    HookContext(
                        db=db,
                        event=event,
                        final_attempt=attempt.final,
                        store=store,
                        journal=journal,
                        operation_id=operation_id,
                        events=events,
                    ),
                )

        if attempt.previous_error is not None:
            await events.emit(
                event=HookRecovered(
                    event_id=event_id,
                    hook=hook_name,
                    attempts=attempt.number,
                    error=attempt.previous_error,
                )
            )

        await records.delete_pending_hook(db=db, event_id=event_id, hook=hook_name)

    @asynccontextmanager
    async def _reserve(self, hook: Hook, event_id: UUID) -> AsyncGenerator[UUID | None]:
        if not hook.external_write:
            yield None
            return

        operation_id = uuid4()
        async with self.tanuki.session_factory.begin() as db:
            if not await records.update_pending_hook_operation(
                db=db, event_id=event_id, hook=hook.name, operation_id=operation_id
            ):
                raise UncertainOperationError(hook.name)

        try:
            yield operation_id
        except UnwrittenError:
            async with self.tanuki.session_factory.begin() as db:
                await records.delete_pending_hook_operation(
                    db=db, event_id=event_id, hook=hook.name, operation_id=operation_id
                )
            raise

    async def finish_legacy(self, event_id: UUID, hook: str) -> None:
        db = self.datasource.sql_session()
        pending = await records.find_pending_hook(db=db, event_id=event_id, hook=hook)
        if pending is not None and pending.failure_id is None:
            await records.delete_pending_hook(db=db, event_id=event_id, hook=hook)

    async def _fire(self, name: str, at: datetime) -> None:
        fired = ScheduleFired(name=name, at=at, key=f"{ScheduleFired.type}:{name}:{at.isoformat()}")
        await self.tanuki.event_store.append(db=self.datasource.sql_session(), events=[fired])


@DBOS.workflow(name="tanuki.react")
async def run_legacy_hook(event_id: str, hook: str) -> None:
    execution = Execution.current()
    await execution.run_hook(event_id=UUID(event_id), hook_name=hook)
    await execution.datasource.run_tx_step_async(
        {"name": "tanuki.finish_legacy", "isolation_level": ISOLATION},
        execution.finish_legacy,
        event_id=UUID(event_id),
        hook=hook,
    )


@DBOS.workflow(name=RUN_HOOK)
async def run_hook(event_id: str, hook: str) -> None:
    await Execution.current().run_hook(event_id=UUID(event_id), hook_name=hook)


@DBOS.workflow(name=FIRE)
async def fire(at: datetime, name: str) -> None:
    await Execution.current().fire(name=name, at=at)
