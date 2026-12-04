import asyncio
import logging

from aiobotocore.session import AioSession

from tanuki.lib.database import create_engine, create_session_factory
from tanuki.lib.dependencies import build_bot_registry
from tanuki.lib.settings import TanukiSettings
from tanuki.queries import lock as locks

SYNC_LOCK_KEY = 7434002


async def sync(settings: TanukiSettings) -> None:
    engine = create_engine(url=settings.database_url)
    session_factory = create_session_factory(engine=engine)
    aws_session = AioSession()

    async with (
        aws_session.create_client("bedrock-agentcore-control", region_name=settings.aws_region) as client,
        session_factory() as db,
    ):
        await locks.create_transaction_lock(db=db, key=SYNC_LOCK_KEY)
        registry = build_bot_registry(db=db, control_client=client, settings=settings)
        await registry.sync_builtins()
        await db.commit()

    await engine.dispose()


def run() -> None:
    logging.basicConfig(level=logging.INFO)
    asyncio.run(sync(settings=TanukiSettings()))


if __name__ == "__main__":
    run()
