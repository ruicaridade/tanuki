import asyncio
import contextlib
import logging
import signal
from collections.abc import Callable
from datetime import timedelta
from uuid import UUID

from aiobotocore.session import AioSession
from aiohttp import ClientSession
from slack_sdk.web.async_client import AsyncWebClient
from sqlalchemy.ext.asyncio import AsyncSession, async_sessionmaker

from tanuki.lib.database import create_engine, create_session_factory
from tanuki.lib.dependencies import build_delivery_runner
from tanuki.lib.logs import configure_logging
from tanuki.lib.settings import TanukiSettings
from tanuki.lib.slack import create_slack_client
from tanuki.proto.event import DeliveryRunProtocol

IDLE_DELAY = timedelta(seconds=1)

logger = logging.getLogger(__name__)

type RunnerFactory = Callable[[AsyncSession], DeliveryRunProtocol]


async def work(settings: TanukiSettings) -> None:
    engine = create_engine(url=settings.database_url)
    session_factory = create_session_factory(engine=engine)
    aws_session = AioSession()
    stopping = asyncio.Event()
    loop = asyncio.get_running_loop()

    for stop_signal in (signal.SIGTERM, signal.SIGINT):
        loop.add_signal_handler(stop_signal, stopping.set)

    async with (
        aws_session.create_client("bedrock-agentcore", region_name=settings.aws_region) as harness_client,
        aws_session.create_client(
            "bedrock-agentcore-control", region_name=settings.aws_region
        ) as control_client,
        ClientSession() as http_session,
    ):
        slack_client: AsyncWebClient = create_slack_client(session=http_session)

        def build_runner(db: AsyncSession) -> DeliveryRunProtocol:
            return build_delivery_runner(
                db=db,
                harness_client=harness_client,
                control_client=control_client,
                slack_client=slack_client,
                settings=settings,
            )

        await _dispatch(
            session_factory=session_factory,
            build_runner=build_runner,
            concurrency=settings.worker_concurrency,
            stopping=stopping,
        )

    await engine.dispose()


async def _dispatch(
    session_factory: async_sessionmaker[AsyncSession],
    build_runner: RunnerFactory,
    concurrency: int,
    stopping: asyncio.Event,
) -> None:
    slots = asyncio.Semaphore(concurrency)
    logger.info("worker started", extra={"concurrency": concurrency})

    async with asyncio.TaskGroup() as group:
        while not stopping.is_set():
            await slots.acquire()
            delivery_id = await _claim(session_factory=session_factory, build_runner=build_runner)

            if delivery_id is None:
                slots.release()
                with contextlib.suppress(TimeoutError):
                    await asyncio.wait_for(stopping.wait(), timeout=IDLE_DELAY.total_seconds())
                continue

            group.create_task(
                _run(
                    session_factory=session_factory,
                    build_runner=build_runner,
                    delivery_id=delivery_id,
                    slots=slots,
                ),
            )

    logger.info("worker stopped")


async def _claim(
    session_factory: async_sessionmaker[AsyncSession], build_runner: RunnerFactory
) -> UUID | None:
    try:
        async with session_factory() as db:
            delivery_id = await build_runner(db).claim_delivery()
            await db.commit()
            return delivery_id
    except Exception:
        logger.exception("delivery claim failed")
        return None


async def _run(
    session_factory: async_sessionmaker[AsyncSession],
    build_runner: RunnerFactory,
    delivery_id: UUID,
    slots: asyncio.Semaphore,
) -> None:
    try:
        async with session_factory() as db:
            await build_runner(db).run_delivery(delivery_id=delivery_id)
            await db.commit()
    except Exception:
        logger.exception("delivery failed", extra={"delivery": str(delivery_id)})
    finally:
        slots.release()


def run() -> None:
    configure_logging()
    asyncio.run(work(settings=TanukiSettings()))


if __name__ == "__main__":
    run()
