import asyncio
from collections.abc import AsyncGenerator
from contextlib import AsyncExitStack, asynccontextmanager, suppress

import uvicorn
from aiobotocore.session import AioSession
from fastapi import FastAPI

from tanuki.lib.database import create_engine, create_session_factory
from tanuki.lib.dreamer import run_dreamer
from tanuki.lib.harness import TanukiState
from tanuki.lib.migrations import read_migration_heads
from tanuki.lib.reconciler import run_reconciler
from tanuki.lib.settings import TanukiSettings
from tanuki.routers import bots, health, instructions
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
            runtime_client = await stack.enter_async_context(
                aws_session.create_client("bedrock-runtime", region_name=resolved_settings.aws_region),
            )
            state: TanukiState = {
                "session_factory": create_session_factory(engine=engine),
                "migration_heads": migration_heads,
                "settings": resolved_settings,
                "harness_client": harness_client,
                "control_client": control_client,
                "runtime_client": runtime_client,
            }
            loops = [
                asyncio.create_task(run_reconciler(state=state)),
                asyncio.create_task(run_dreamer(state=state)),
            ]

            yield state

            for loop in loops:
                loop.cancel()

            for loop in loops:
                with suppress(asyncio.CancelledError):
                    await loop

        await engine.dispose()

    app = FastAPI(title="Tanuki", lifespan=lifespan)
    app.include_router(health.router)
    app.include_router(bots.router)
    app.include_router(instructions.router)
    register_error_handlers(app=app)
    return app


def run() -> None:
    settings = TanukiSettings()
    uvicorn.run(create_app(settings=settings), host=settings.host, port=settings.port, loop="uvloop")


if __name__ == "__main__":
    run()
