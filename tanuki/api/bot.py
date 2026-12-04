from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager

import uvicorn
from fastapi import FastAPI

from tanuki.lib.agent import BotState, create_agent
from tanuki.lib.database import create_engine, create_session_factory
from tanuki.lib.migrations import read_migration_heads
from tanuki.lib.settings import BotSettings
from tanuki.routers import health


def create_app(settings: BotSettings | None = None) -> FastAPI:
    resolved_settings = settings or BotSettings()
    migration_heads = read_migration_heads(name="bot")

    @asynccontextmanager
    async def lifespan(_app: FastAPI) -> AsyncGenerator[BotState]:
        engine = create_engine(url=resolved_settings.database_url)
        yield {
            "session_factory": create_session_factory(engine=engine),
            "migration_heads": migration_heads,
            "agent": create_agent(model=resolved_settings.model),
        }
        await engine.dispose()

    app = FastAPI(title="Tanuki Bot", lifespan=lifespan)
    app.include_router(health.router)
    return app


def run() -> None:
    settings = BotSettings()
    uvicorn.run(create_app(settings=settings), host=settings.host, port=settings.port, loop="uvloop")


if __name__ == "__main__":
    run()
