import asyncio
import contextlib
import logging
from datetime import timedelta

from tanuki.lib.clock import utc_now
from tanuki.lib.runtime import TanukiRuntime
from tanuki.schema.events.tanuki import ScheduleFired

TICK = timedelta(seconds=15)

logger = logging.getLogger(__name__)


class Scheduler:
    def __init__(self, runtime: TanukiRuntime) -> None:
        self.runtime = runtime

    async def run(self, stopping: asyncio.Event) -> None:
        while not stopping.is_set():
            await self._fire()

            with contextlib.suppress(TimeoutError):
                await asyncio.wait_for(stopping.wait(), timeout=TICK.total_seconds())

    async def _fire(self) -> None:
        now = utc_now()
        fired = [
            ScheduleFired(
                name=name,
                slot=int(now.timestamp() // every.total_seconds()),
                key=f"{ScheduleFired.type}:{name}:{int(now.timestamp() // every.total_seconds())}",
            )
            for name, every in self.runtime.plugin_registry.schedules.items()
        ]

        if not fired:
            return

        try:
            async with self.runtime.session_factory() as db:
                await self.runtime.event_store.append(db=db, events=fired)
                await db.commit()
        except Exception:
            logger.exception("schedule tick failed")
