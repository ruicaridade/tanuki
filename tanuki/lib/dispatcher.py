import asyncio
import logging
from datetime import datetime, timedelta

from opentelemetry.trace import SpanKind, Status, StatusCode

from tanuki.lib.clock import utc_now
from tanuki.lib.plugin import Fail, HookContext, Retry
from tanuki.lib.runtime import TanukiRuntime
from tanuki.lib.tracing import event_span
from tanuki.queries.event import NOTIFY_CHANNEL
from tanuki.schema.invocation import InvocationClaim

RETRY_DELAYS = (timedelta(seconds=30), timedelta(minutes=2), timedelta(minutes=10))
POLL_INTERVAL = timedelta(seconds=2)
LINK_AFTER = timedelta(minutes=1)

logger = logging.getLogger(__name__)


class Dispatcher:
    def __init__(self, runtime: TanukiRuntime, concurrency: int) -> None:
        self.runtime = runtime
        self.concurrency = concurrency
        self.wakeup = asyncio.Event()

    async def run(self, stopping: asyncio.Event) -> None:
        slots = asyncio.Semaphore(self.concurrency)
        logger.info("dispatcher started", extra={"concurrency": self.concurrency})

        async with asyncio.TaskGroup() as group:
            group.create_task(self._listen(stopping=stopping))

            while not stopping.is_set():
                await slots.acquire()
                claim = await self._claim()

                if claim is None:
                    slots.release()
                    await self._idle(stopping=stopping)
                    continue

                group.create_task(self._run(claim=claim, slots=slots))

        logger.info("dispatcher stopped")

    async def _idle(self, stopping: asyncio.Event) -> None:
        waiters = [asyncio.ensure_future(self.wakeup.wait()), asyncio.ensure_future(stopping.wait())]
        await asyncio.wait(
            waiters, timeout=POLL_INTERVAL.total_seconds(), return_when=asyncio.FIRST_COMPLETED
        )

        for waiter in waiters:
            waiter.cancel()

        self.wakeup.clear()

    async def _listen(self, stopping: asyncio.Event) -> None:
        try:
            async with self.runtime.engine.connect() as connection:
                raw = await connection.get_raw_connection()
                driver = raw.driver_connection

                if driver is None:
                    return

                await driver.add_listener(NOTIFY_CHANNEL, self._notified)
                await stopping.wait()
                await driver.remove_listener(NOTIFY_CHANNEL, self._notified)
        except Exception:
            logger.exception("dispatcher stopped listening; polling instead")

    def _notified(self, *_arguments: object) -> None:
        self.wakeup.set()

    async def _claim(self) -> InvocationClaim | None:
        try:
            async with self.runtime.session_factory() as db:
                claim = await self.runtime.event_store.claim(db=db)
                await db.commit()
                return claim
        except Exception:
            logger.exception("invocation claim failed")
            return None

    async def _run(self, claim: InvocationClaim, slots: asyncio.Semaphore) -> None:
        try:
            await self._invoke(claim=claim)
        finally:
            slots.release()

    async def _invoke(self, claim: InvocationClaim) -> None:
        handler = self.runtime.plugin_registry.resolve(handler=claim.handler)
        linked = claim.attempt > 1 or utc_now() - claim.event.occurred_at > LINK_AFTER
        reason: str
        retry_at: datetime | None = None
        final = False

        with event_span(
            name=claim.handler, trace_parent=claim.event.trace_parent, linked=linked, kind=SpanKind.CONSUMER
        ) as span:
            span.set_attribute("tanuki.event.type", claim.event.type)
            span.set_attribute("tanuki.event.id", str(claim.event.id))
            span.set_attribute("tanuki.event.correlation_id", str(claim.event.chain_id))
            span.set_attribute("tanuki.invocation.attempt", claim.attempt)

            async with self.runtime.session_factory() as db:
                context = HookContext(
                    db=db,
                    event=claim.event,
                    attempt=claim.attempt,
                    max_attempts=claim.max_attempts,
                    events=self.runtime.event_lookup,
                )

                try:
                    if handler is None:
                        raise Fail(reason=f"no handler is registered as {claim.handler!r}")

                    await handler(claim.event, context)

                    for event, available_at in context.emitted:
                        await self.runtime.event_store.append(
                            db=db, events=[event], available_at=available_at
                        )

                    await self.runtime.event_store.complete(db=db, claim=claim)
                    await db.commit()
                    return
                except Retry as retry:
                    reason, retry_at = retry.reason, retry.at
                except Fail as failure:
                    reason, final = failure.reason, True
                except Exception as error:
                    logger.exception(
                        "hook failed", extra={"handler": claim.handler, "event": str(claim.event.id)}
                    )
                    reason = str(error) or type(error).__name__

            span.set_status(Status(StatusCode.ERROR, reason))

        await self._settle(claim=claim, reason=reason, retry_at=retry_at, final=final)

    async def _settle(
        self, claim: InvocationClaim, reason: str, retry_at: datetime | None, final: bool
    ) -> None:
        exhausted = final or claim.attempt >= claim.max_attempts

        try:
            async with self.runtime.session_factory() as db:
                if exhausted:
                    await self.runtime.event_store.fail(db=db, claim=claim, reason=reason)
                else:
                    delay = RETRY_DELAYS[min(claim.attempt, len(RETRY_DELAYS)) - 1]
                    available_at = retry_at or utc_now() + delay
                    await self.runtime.event_store.retry(
                        db=db, claim=claim, reason=reason, available_at=available_at
                    )

                await db.commit()
        except Exception:
            logger.exception(
                "invocation result wasn't saved; its lease will expire", extra={"handler": claim.handler}
            )
            return

        logger.info(
            "invocation failed" if exhausted else "invocation retrying",
            extra={
                "handler": claim.handler,
                "event": str(claim.event.id),
                "attempt": claim.attempt,
                "reason": reason,
            },
        )
