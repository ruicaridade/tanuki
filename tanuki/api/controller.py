from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager

import uvicorn
from fastapi import FastAPI

from tanuki.lib.database import DatabaseState, create_engine, create_session_factory
from tanuki.lib.migrations import read_migration_heads
from tanuki.lib.settings import ControllerSettings
from tanuki.routers import health


def create_app(settings: ControllerSettings | None = None) -> FastAPI:
    resolved_settings = settings or ControllerSettings()
    migration_heads = read_migration_heads(name="controller")

    @asynccontextmanager
    async def lifespan(_app: FastAPI) -> AsyncGenerator[DatabaseState]:
        engine = create_engine(url=resolved_settings.database_url)
        yield {
            "session_factory": create_session_factory(engine=engine),
            "migration_heads": migration_heads,
        }
        await engine.dispose()

    app = FastAPI(title="Tanuki Controller", lifespan=lifespan)
    app.include_router(health.router)
    return app


def run() -> None:
    settings = ControllerSettings()
    uvicorn.run(create_app(settings=settings), host=settings.host, port=settings.port, loop="uvloop")


if __name__ == "__main__":
    run()
