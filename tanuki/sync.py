import asyncio

from aiobotocore.session import AioSession
from aiohttp import ClientSession

from tanuki.lib.database import create_engine, create_session_factory
from tanuki.lib.dependencies import build_bot_registry, build_slack_sync
from tanuki.lib.logs import configure_logging
from tanuki.lib.settings import TanukiSettings
from tanuki.lib.slack import create_slack_client
from tanuki.queries import lock as locks

SYNC_LOCK_KEY = 7434002


async def sync(settings: TanukiSettings) -> None:
    engine = create_engine(url=settings.database_url)
    session_factory = create_session_factory(engine=engine)
    aws_session = AioSession()

    async with (
        aws_session.create_client("bedrock-agentcore-control", region_name=settings.aws_region) as client,
        ClientSession() as http_session,
        session_factory() as db,
    ):
        slack_client = create_slack_client(session=http_session)
        await locks.create_transaction_lock(db=db, key=SYNC_LOCK_KEY)
        registry = build_bot_registry(
            db=db, control_client=client, slack_client=slack_client, settings=settings
        )
        await registry.sync_builtins()
        await build_slack_sync(db=db, client=slack_client, settings=settings).sync_apps()
        await db.commit()

    await engine.dispose()


def run() -> None:
    configure_logging()
    asyncio.run(sync(settings=TanukiSettings()))


if __name__ == "__main__":
    run()
