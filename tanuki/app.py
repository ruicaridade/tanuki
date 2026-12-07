import asyncio
import logging
from collections.abc import AsyncGenerator
from contextlib import AsyncExitStack, asynccontextmanager
from datetime import timedelta
from uuid import uuid7

import uvicorn
from aiobotocore.config import AioConfig
from aiobotocore.session import AioSession
from fastapi import FastAPI

from tanuki.hooks.archive import ArchivePlugin
from tanuki.hooks.bots import BotsPlugin
from tanuki.hooks.skills import SkillsPlugin
from tanuki.hooks.turns import TurnsPlugin
from tanuki.lib.access_log import SecretQueryFilter
from tanuki.lib.database import create_engine, create_session_factory
from tanuki.lib.dispatcher import Dispatcher
from tanuki.lib.harness import TanukiState
from tanuki.lib.logs import configure_logging
from tanuki.lib.migrations import read_migration_heads
from tanuki.lib.plugin import Plugin
from tanuki.lib.registry import PluginRegistry
from tanuki.lib.runtime import TanukiRuntime
from tanuki.lib.scheduler import Scheduler
from tanuki.lib.settings import TanukiSettings
from tanuki.lib.tracing import configure_tracing
from tanuki.proto.event import ColdStorageProtocol
from tanuki.proto.skill import SkillStoreProtocol
from tanuki.routers import bots, events, health, subscriptions
from tanuki.routers.errors import register_error_handlers
from tanuki.schema.events.tanuki import TanukiStarted
from tanuki.services.cold_storages.s3 import S3ColdStorage
from tanuki.services.event_stores.postgres import PostgresEventStore
from tanuki.services.skill_stores.s3 import S3SkillStore

INVOCATION_LEASE = timedelta(minutes=30)

logger = logging.getLogger(__name__)


class Tanuki:
    def __init__(self, settings: TanukiSettings | None = None) -> None:
        self.settings = settings or TanukiSettings()
        self.version = self.settings.version or f"dev-{uuid7().hex}"
        self.registry = PluginRegistry()

        for plugin in (BotsPlugin(), TurnsPlugin(), ArchivePlugin(), SkillsPlugin()):
            self.register(plugin=plugin)

    def register(self, plugin: Plugin) -> None:
        self.registry.register(plugin=plugin)

    def api(self) -> FastAPI:
        app = FastAPI(title="Tanuki", version=self.version, lifespan=self._lifespan)
        app.include_router(health.router)
        app.include_router(bots.router)
        app.include_router(subscriptions.router)
        app.include_router(events.router)

        for plugin in self.registry.plugins.values():
            for router in plugin.routers():
                app.include_router(router, prefix=f"/plugins/{plugin.name}")

        register_error_handlers(app=app)
        return app

    def run(self) -> None:
        configure_logging()
        configure_tracing(version=self.version)
        logging.getLogger("uvicorn.access").addFilter(SecretQueryFilter())
        uvicorn.run(self.api(), host=self.settings.host, port=self.settings.port, loop="uvloop")

    @asynccontextmanager
    async def _lifespan(self, _app: FastAPI) -> AsyncGenerator[TanukiState]:
        settings = self.settings
        engine = create_engine(url=settings.database_url)
        aws_session = AioSession()
        stopping = asyncio.Event()

        async with AsyncExitStack() as stack:
            harness_client = await stack.enter_async_context(
                aws_session.create_client(
                    "bedrock-agentcore",
                    region_name=settings.aws_region,
                    config=AioConfig(read_timeout=settings.harness_read_timeout),
                ),
            )
            control_client = await stack.enter_async_context(
                aws_session.create_client("bedrock-agentcore-control", region_name=settings.aws_region),
            )
            logs_client = await stack.enter_async_context(
                aws_session.create_client("logs", region_name=settings.aws_region),
            )
            s3_client = await stack.enter_async_context(
                aws_session.create_client("s3", region_name=settings.aws_region),
            )
            cold_storage: ColdStorageProtocol | None = None
            skill_store: SkillStoreProtocol | None = None

            if settings.archive_bucket is not None:
                cold_storage = S3ColdStorage(client=s3_client, bucket=settings.archive_bucket)

            if settings.skills_bucket is not None:
                skill_store = S3SkillStore(client=s3_client, bucket=settings.skills_bucket)

            store = PostgresEventStore(matcher=self.registry, lease=INVOCATION_LEASE)
            runtime = TanukiRuntime(
                version=self.version,
                settings=settings,
                engine=engine,
                session_factory=create_session_factory(engine=engine),
                harness_client=harness_client,
                control_client=control_client,
                logs_client=logs_client,
                cold_storage=cold_storage,
                skill_store=skill_store,
                event_store=store,
                event_lookup=store,
                plugin_registry=self.registry,
            )

            for plugin in self.registry.plugins.values():
                plugin.bind(runtime=runtime)
                await stack.enter_async_context(plugin.lifespan(runtime=runtime))

            async with runtime.session_factory() as db:
                await store.append(
                    db=db,
                    events=[TanukiStarted(version=self.version, key=f"{TanukiStarted.type}:{self.version}")],
                )
                await db.commit()

            dispatcher = Dispatcher(runtime=runtime, concurrency=settings.dispatch_concurrency)
            background = [
                asyncio.create_task(dispatcher.run(stopping=stopping)),
                asyncio.create_task(Scheduler(runtime=runtime).run(stopping=stopping)),
            ]

            try:
                yield {
                    "session_factory": runtime.session_factory,
                    "migration_heads": read_migration_heads(),
                    "runtime": runtime,
                }
            finally:
                stopping.set()
                await asyncio.gather(*background, return_exceptions=True)
                logger.info("tanuki stopped", extra={"version": self.version})

        await engine.dispose()
