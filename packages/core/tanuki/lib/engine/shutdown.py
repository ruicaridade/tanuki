import asyncio
import logging
import signal
import threading
from collections.abc import AsyncGenerator, Sequence
from contextlib import asynccontextmanager, suppress
from datetime import timedelta
from types import FrameType

from tanuki.lib.engine.execution import Execution
from tanuki.plugin.runtime import RuntimePlugin

DRAIN_TIMEOUT = timedelta(minutes=8, seconds=30)
SETTLE_TIMEOUT = timedelta(seconds=30)

logger = logging.getLogger(__name__)


class Shutdown:
    def __init__(self, runtimes: Sequence[RuntimePlugin]) -> None:
        self.runtimes = runtimes
        self.requested = False

    @asynccontextmanager
    async def listen(self) -> AsyncGenerator[None]:
        previous = signal.getsignal(signal.SIGTERM)

        if threading.current_thread() is not threading.main_thread() or not callable(previous):
            yield
            return

        loop = asyncio.get_running_loop()
        requested = asyncio.Event()

        async def drain() -> None:
            await requested.wait()
            await self._drain()
            previous(signal.SIGTERM, None)

        def terminate(number: int, frame: FrameType | None) -> None:
            if self.requested:
                previous(number, frame)
                return

            self.requested = True
            loop.call_soon_threadsafe(requested.set)

        task = asyncio.create_task(drain())
        signal.signal(signal.SIGTERM, terminate)

        try:
            yield
        finally:
            signal.signal(signal.SIGTERM, previous)
            task.cancel()
            with suppress(asyncio.CancelledError):
                await task

    async def finish(self) -> None:
        await Execution.stop(patience=SETTLE_TIMEOUT if self.requested else DRAIN_TIMEOUT)

    async def _drain(self) -> None:
        logger.info("tanuki draining")

        try:
            async with asyncio.timeout(DRAIN_TIMEOUT.total_seconds()), asyncio.TaskGroup() as group:
                for runtime in self.runtimes:
                    group.create_task(runtime.drain())
        except TimeoutError:
            logger.warning("Stopping with bot turns still running")
        except Exception:
            logger.exception("Could not drain the runtimes")
