import asyncio
import logging

from sqlalchemy.exc import SQLAlchemyError

from tanuki.lib.clock import last_scheduled_at, utc_now
from tanuki.lib.dependencies import build_dreamer
from tanuki.lib.harness import TanukiState

DREAM_CHECK_INTERVAL_SECONDS = 900.0

logger = logging.getLogger(__name__)


async def run_dreamer(state: TanukiState) -> None:
    while True:
        await _dream(state=state)
        await asyncio.sleep(DREAM_CHECK_INTERVAL_SECONDS)


async def _dream(state: TanukiState) -> None:
    scheduled_at = last_scheduled_at(now=utc_now(), hour=state["settings"].dream_hour)

    try:
        async with state["session_factory"]() as db:
            dreamer = build_dreamer(db=db, state=state)
            await dreamer.dream(scheduled_at=scheduled_at)
            await db.commit()
    except SQLAlchemyError:
        logger.exception("bot dreaming failed")
