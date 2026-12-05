import logging
from collections.abc import AsyncGenerator
from contextlib import AsyncExitStack, asynccontextmanager

import uvicorn
from aiobotocore.session import AioSession
from aiohttp import ClientSession
from fastapi import FastAPI

from tanuki.lib.access_log import SecretQueryFilter
from tanuki.lib.database import create_engine, create_session_factory
from tanuki.lib.harness import TanukiState
from tanuki.lib.logs import configure_logging
from tanuki.lib.migrations import read_migration_heads
from tanuki.lib.settings import TanukiSettings
from tanuki.lib.slack import create_slack_client
from tanuki.routers import bot_slack, bots, health, instructions, slack
from tanuki.routers.errors import register_error_handlers


def create_app(settings: TanukiSettings | None = None) -> FastAPI:
    resolved_settings = settings or TanukiSettings()
    migration_heads = read_migration_heads()

    @asynccontextmanager
    async def lifespan(_app: FastAPI) -> AsyncGenerator[TanukiState]:
        engine = create_engine(url=resolved_settings.database_url)
        aws_session = AioSession()

        async with AsyncExitStack() as stack:
            harness_client = await stack.enter_async_context(
                aws_session.create_client("bedrock-agentcore", region_name=resolved_settings.aws_region),
            )
            control_client = await stack.enter_async_context(
                aws_session.create_client(
                    "bedrock-agentcore-control", region_name=resolved_settings.aws_region
                ),
            )
            http_session = await stack.enter_async_context(ClientSession())
            state: TanukiState = {
                "session_factory": create_session_factory(engine=engine),
                "migration_heads": migration_heads,
                "settings": resolved_settings,
                "harness_client": harness_client,
                "control_client": control_client,
                "slack_client": create_slack_client(session=http_session),
            }

            yield state

        await engine.dispose()

    app = FastAPI(title="Tanuki", lifespan=lifespan)
    app.include_router(health.router)
    app.include_router(bots.router)
    app.include_router(instructions.router)
    app.include_router(bot_slack.router)
    app.include_router(slack.router)
    register_error_handlers(app=app)
    return app


def run() -> None:
    settings = TanukiSettings()
    configure_logging()
    logging.getLogger("uvicorn.access").addFilter(SecretQueryFilter())
    uvicorn.run(create_app(settings=settings), host=settings.host, port=settings.port, loop="uvloop")


if __name__ == "__main__":
    run()
