import asyncio
import logging
from collections.abc import Sequence
from datetime import datetime, timedelta
from typing import ClassVar, Final
from uuid import UUID, uuid4

from dbos import DBOS, AsyncSQLAlchemyDatasource, DBOSClient
from opentelemetry.trace import SpanKind
from pydantic import ValidationError
from pydantic_ai.exceptions import ModelRequestRejectedError, UnexpectedModelBehavior
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.control import ApprovalPendingError
from tanuki.errors.hook import (
    HookRegistrationError,
    MissingEventError,
    ReplayConflictError,
    UncertainOperationError,
)
from tanuki.lib.checkpoints import TurnJournal
from tanuki.lib.clock import utc_now
from tanuki.lib.events import EventSink
from tanuki.lib.hooks import HookContext, Schedule
from tanuki.lib.queue import MATCHES, REACT, REACTIONS, SERIAL, TURN_HOOK
from tanuki.lib.runtime import TanukiRuntime
from tanuki.lib.schedules import FIRE
from tanuki.lib.tracing import event_span
from tanuki.queries import checkpoint as checkpoints
from tanuki.queries import event as records
from tanuki.queries.control import find_control
from tanuki.schema.events.bot import TURN_OUTCOMES, BotTurnFailed, BotTurnRequested
from tanuki.schema.events.control import OperationBlocked
from tanuki.schema.events.tanuki import HookFailed, ScheduleFired
from tanuki.schema.workflow import WorkflowWriteRequested

APPLICATION = "tanuki"
APPLICATION_VERSION = "tanuki"
SCHEMA = "dbos"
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
            "scheduler_polling_interval_sec": 1.0,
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

        declared = list(schedules)
        async with self.runtime.session_factory() as db:
            for plugin in self.runtime.plugin_registry.plugins.values():
                declared.extend(await plugin.load_schedules(db=db))

        await self.runtime.scheduler.reconcile(schedules=declared)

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

    @staticmethod
    async def stop() -> None:
        try:
            await asyncio.to_thread(
                DBOS.destroy, workflow_completion_timeout_sec=int(DRAIN_TIMEOUT.total_seconds())
            )
        finally:
            Execution.active = None

    async def react(self, event_id: UUID, hook_name: str) -> None:
        for attempt, delay in enumerate((*RETRY_DELAYS, None), start=1):
            try:
                if hook_name == TURN_HOOK:
                    while True:
                        pending = await DBOS.run_step_async(
                            {"name": hook_name},
                            self._turn,
                            event_id=event_id,
                            attempt=attempt,
                            final_attempt=delay is None,
                        )
                        if pending is None:
                            break
                        await DBOS.recv_async(topic=pending, timeout_seconds=86400)
                else:
                    await self.datasource.run_tx_step_async(
                        {"name": hook_name, "isolation_level": ISOLATION},
                        self._transact,
                        hook_name=hook_name,
                        event_id=event_id,
                        attempt=attempt,
                        final_attempt=delay is None,
                    )
                return
            except Exception as error:
                logger.exception(
                    "hook failed", extra={"hook": hook_name, "event": str(event_id), "attempt": attempt}
                )
                declared = self.runtime.hooks.resolve(name=hook_name)
                if (
                    delay is None
                    or (hook_name == TURN_HOOK and isinstance(error, UnexpectedModelBehavior))
                    or (declared is not None and declared.external_write)
                    or isinstance(
                        error,
                        (
                            UncertainOperationError,
                            MissingEventError,
                            ModelRequestRejectedError,
                            HookRegistrationError,
                            ReplayConflictError,
                        ),
                    )
                ):
                    await self.datasource.run_tx_step_async(
                        {"name": "tanuki.fail", "isolation_level": ISOLATION},
                        self._fail,
                        event_id=event_id,
                        hook_name=hook_name,
                        attempts=attempt,
                        error=type(error).__name__,
                    )
                    return

            await DBOS.sleep_async(seconds=delay.total_seconds())

    async def _fail(self, event_id: UUID, hook_name: str, attempts: int, error: str) -> None:
        db = self.datasource.sql_session()
        store = self.runtime.event_store
        record = await records.find_event_record(db=db, event_id=event_id)
        chain = event_id if record is None else record.correlation_id
        pending = await records.find_reaction(db=db, event_id=event_id, hook=hook_name)
        operation_id = None if pending is None else pending.operation_id
        operation = hook_name if operation_id is not None else None

        if hook_name == TURN_HOOK:
            for row in await checkpoints.list_checkpoints(db=db, request_id=event_id):
                if row.result is None:
                    operation = row.step
                    operation_id = row.operation_id
                    break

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
        await records.update_reaction_failure(db=db, event_id=event_id, hook=hook_name, failure_id=failure.id)

        if (
            hook_name != TURN_HOOK
            or record is None
            or await store.exists_caused(db=db, causation_id=event_id, event_types=TURN_OUTCOMES)
        ):
            return

        try:
            request = await store.get_event(db=db, event_id=event_id)
        except KeyError, ValidationError:
            return

        if isinstance(request, BotTurnRequested):
            await EventSink(db=db, store=store, cause=request).emit(
                event=BotTurnFailed(
                    key=f"{BotTurnFailed.type}:{event_id}",
                    bot_id=request.bot_id,
                    origin_event_id=request.origin_event_id,
                    origin_plugin=request.origin_plugin,
                    conversation_key=request.conversation_key,
                    delivery=request.delivery,
                    initiator_user_id=None,
                    reason="A tool's outcome needs reconciliation"
                    if operation is not None
                    else "The bot could not complete this turn",
                )
            )

    async def fire(self, name: str, at: datetime) -> None:
        await self.datasource.run_tx_step_async(
            {"name": FIRE, "isolation_level": ISOLATION}, self._fire, name=name, at=at
        )

    async def _transact(self, hook_name: str, event_id: UUID, attempt: int, final_attempt: bool) -> None:
        db = self.datasource.sql_session()
        await self._run(
            db=db, hook_name=hook_name, event_id=event_id, attempt=attempt, final_attempt=final_attempt
        )

    async def _turn(self, event_id: UUID, attempt: int, final_attempt: bool) -> str | None:
        async with self.runtime.session_factory() as db:
            journal = TurnJournal(db=db, request_id=event_id, commit=db.commit)
            await journal.load()
            try:
                await self._run(
                    db=db,
                    hook_name=TURN_HOOK,
                    event_id=event_id,
                    attempt=attempt,
                    final_attempt=final_attempt,
                    journal=journal,
                )
            except ApprovalPendingError as pending:
                await db.commit()
                return str(pending.approval_id)
            await checkpoints.delete_checkpoints(db=db, request_id=event_id)
            await db.commit()
            return None

    async def _run(
        self,
        *,
        db: AsyncSession,
        hook_name: str,
        event_id: UUID,
        attempt: int,
        final_attempt: bool,
        journal: TurnJournal | None = None,
    ) -> None:
        hook = self.runtime.hooks.resolve(name=hook_name)
        if hook is None:
            raise HookRegistrationError(f"no hook is registered as {hook_name!r}")

        store = self.runtime.event_store
        event = await store.get_event(db=db, event_id=event_id)

        if event is None:
            raise MissingEventError(str(event_id))

        events = EventSink(db=db, store=store, cause=event)
        operation_id = None
        if hook.external_write:
            bot_id = (
                event.binding.bot_id
                if isinstance(event, WorkflowWriteRequested)
                else getattr(event, "bot_id", None)
            )
            if isinstance(bot_id, UUID):
                policy = await find_control(db=db, bot_id=bot_id)
                if policy and policy.paused:
                    await events.emit(event=OperationBlocked(bot_id=bot_id, hook=hook_name))
                    await records.delete_reaction(db=db, event_id=event_id, hook=hook_name)
                    return

            operation_id = uuid4()
            async with self.runtime.session_factory.begin() as reservation:
                if not await records.update_reaction_operation(
                    db=reservation, event_id=event_id, hook=hook.name, operation_id=operation_id
                ):
                    raise UncertainOperationError(hook.name)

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
                    journal=journal,
                    operation_id=operation_id,
                    events=events,
                ),
            )

        await records.delete_reaction(db=db, event_id=event_id, hook=hook_name)

    async def finish_legacy(self, event_id: UUID, hook: str) -> None:
        db = self.datasource.sql_session()
        pending = await records.find_reaction(db=db, event_id=event_id, hook=hook)
        if pending is not None and pending.failure_id is None:
            await records.delete_reaction(db=db, event_id=event_id, hook=hook)

    async def _fire(self, name: str, at: datetime) -> None:
        fired = ScheduleFired(name=name, at=at, key=f"{ScheduleFired.type}:{name}:{at.isoformat()}")
        await self.runtime.event_store.append(db=self.datasource.sql_session(), events=[fired])


@DBOS.workflow(name="tanuki.react")
async def legacy_react(event_id: str, hook: str) -> None:
    execution = Execution.current()
    await execution.react(event_id=UUID(event_id), hook_name=hook)
    await execution.datasource.run_tx_step_async(
        {"name": "tanuki.finish_legacy", "isolation_level": ISOLATION},
        execution.finish_legacy,
        event_id=UUID(event_id),
        hook=hook,
    )


@DBOS.workflow(name=REACT)
async def react(event_id: str, hook: str) -> None:
    await Execution.current().react(event_id=UUID(event_id), hook_name=hook)


@DBOS.workflow(name=FIRE)
async def fire(at: datetime, name: str) -> None:
    await Execution.current().fire(name=name, at=at)
