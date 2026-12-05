import asyncio
import logging
from datetime import timedelta

from aiobotocore.session import AioSession

from tanuki.lib.clock import utc_now
from tanuki.lib.database import create_engine, create_session_factory
from tanuki.lib.dependencies import build_dreamer
from tanuki.lib.logs import configure_logging
from tanuki.lib.settings import TanukiSettings

DREAM_COOLDOWN = timedelta(hours=12)

logger = logging.getLogger(__name__)


async def dream(settings: TanukiSettings) -> None:
    engine = create_engine(url=settings.database_url)
    session_factory = create_session_factory(engine=engine)
    aws_session = AioSession()

    async with (
        aws_session.create_client("bedrock-runtime", region_name=settings.aws_region) as client,
        session_factory() as db,
    ):
        dreamer = build_dreamer(db=db, client=client, settings=settings)
        due = await dreamer.list_due_bots(before=utc_now() - DREAM_COOLDOWN)
        logger.info("bots due for dreaming", extra={"count": len(due)})

        for bot in due:
            await dreamer.dream(bot=bot)
            await db.commit()

    await engine.dispose()


def run() -> None:
    configure_logging()
    asyncio.run(dream(settings=TanukiSettings()))


if __name__ == "__main__":
    run()
