import asyncio
import logging

from sqlalchemy.exc import SQLAlchemyError

from tanuki.lib.dependencies import build_bot_registry
from tanuki.lib.harness import TanukiState

RECONCILE_INTERVAL_SECONDS = 10.0

logger = logging.getLogger(__name__)


async def run_reconciler(state: TanukiState) -> None:
    synced = False

    while True:
        synced = await _reconcile(state=state, sync_builtins=not synced) or synced
        await asyncio.sleep(RECONCILE_INTERVAL_SECONDS)


async def _reconcile(state: TanukiState, sync_builtins: bool) -> bool:
    try:
        async with state["session_factory"]() as db:
            registry = build_bot_registry(db=db, state=state)

            if sync_builtins:
                await registry.sync_builtins()

            await registry.refresh_pending()
            await db.commit()
    except SQLAlchemyError:
        logger.exception("bot reconciliation failed")
        return False

    return True
