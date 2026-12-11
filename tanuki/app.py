import logging
from collections.abc import AsyncGenerator, Sequence
from contextlib import AsyncExitStack, asynccontextmanager
from pathlib import Path
from uuid import uuid7

import uvicorn
from aiobotocore.session import AioSession
from dbos import AsyncSQLAlchemyDatasource
from fastapi import FastAPI

from tanuki.hooks.archive import ArchiveHooks
from tanuki.hooks.bots import BotHooks
from tanuki.hooks.subscriptions import SubscriptionHooks
from tanuki.hooks.turns import TurnHooks
from tanuki.lib.access_log import SecretQueryFilter
from tanuki.lib.database import create_engine, create_session_factory
from tanuki.lib.execution import SCHEMA, Execution, configure
from tanuki.lib.hooks import DeclaredHooks, HookRegistry
from tanuki.lib.logs import configure_logging
from tanuki.lib.migrations import read_migration_heads
from tanuki.lib.plugin import Plugin
from tanuki.lib.queue import QUEUES, ReactionQueue
from tanuki.lib.registry import PluginRegistry
from tanuki.lib.runtime import TanukiRuntime
from tanuki.lib.settings import TanukiSettings
from tanuki.lib.skills import load_global_skills
from tanuki.lib.state import TanukiState
from tanuki.lib.tracing import configure_telemetry
from tanuki.routers import bots, connections, events, health, subscriptions, users
from tanuki.routers.errors import register_error_handlers
from tanuki.schema.events.tanuki import TanukiStarted
from tanuki.services.archive import EventArchive
from tanuki.services.events import EventStore
from tanuki.services.model_catalog import ModelCatalog
from tanuki.services.workspace import LocalWorkspace

BODY_LIMIT = 1024 * 1024

logger = logging.getLogger(__name__)


class Tanuki:
    def __init__(
        self, settings: TanukiSettings | None = None, skill_directories: Sequence[Path] = ()
    ) -> None:
        self.settings = settings or TanukiSettings()
        self.skill_directories = tuple(skill_directories)
        self.version = self.settings.version or f"dev-{uuid7().hex}"
        self.registry = PluginRegistry()
        self.declared = DeclaredHooks()
        turns = TurnHooks()
        self.core = (BotHooks(), turns, *(() if self.settings.archive_bucket is None else (ArchiveHooks(),)))
        self.hooks = HookRegistry(
            sources=[self.declared, SubscriptionHooks(catalog=self.registry, turns=turns)]
        )

        for hooks in self.core:
            self.declared.add(hooks=hooks)

    def register(self, plugin: Plugin) -> None:
        self.registry.register(plugin=plugin)
        self.declared.add(hooks=plugin)

    def api(self) -> FastAPI:
        app = FastAPI(title="Tanuki", version=self.version, lifespan=self._lifespan, max_body_size=BODY_LIMIT)
        app.include_router(health.router)
        app.include_router(users.router)
        app.include_router(bots.router)
        app.include_router(subscriptions.router)
        app.include_router(connections.router)
        app.include_router(events.router)

        for plugin in self.registry.plugins.values():
            for router in plugin.routers():
                app.include_router(router, prefix=f"/plugins/{plugin.name}")

        register_error_handlers(app=app)
        return app

    def run(self) -> None:
        configure_logging()
        configure_telemetry(version=self.version)
        logging.getLogger("uvicorn.access").addFilter(SecretQueryFilter())
        uvicorn.run(self.api(), host=self.settings.host, port=self.settings.port, loop="uvloop")

    @asynccontextmanager
    async def _lifespan(self, _app: FastAPI) -> AsyncGenerator[TanukiState]:
        settings = self.settings
        skills = await load_global_skills(directories=self.skill_directories)
        engine = create_engine(url=settings.database_url)
        client = configure(database_url=settings.database_url)

        async with AsyncExitStack() as stack:
            archive = (
                None
                if settings.archive_bucket is None
                else EventArchive(
                    client=await stack.enter_async_context(
                        AioSession().create_client(
                            "s3",
                            region_name=settings.archive_region,
                            endpoint_url=settings.archive_endpoint_url,
                        ),
                    ),
                    bucket=settings.archive_bucket,
                )
            )
            models = ModelCatalog(
                plugins=self.registry.model_plugins, default_model_id=settings.default_model_id
            )
            store = EventStore(matcher=self.hooks, queue=ReactionQueue(client=client))
            runtime = TanukiRuntime(
                version=self.version,
                settings=settings,
                engine=engine,
                session_factory=create_session_factory(engine=engine),
                models=models,
                workspace=self.registry.sandbox or LocalWorkspace(root=settings.workspace_dir),
                archive=archive,
                event_store=store,
                plugin_registry=self.registry,
                hooks=self.hooks,
                skills=skills,
            )

            for hooks in self.core:
                hooks.bind(runtime=runtime)

            for plugin in self.registry.plugins.values():
                plugin.bind(runtime=runtime)
                await stack.enter_async_context(plugin.lifespan(runtime=runtime))

            execution_engine = create_engine(
                url=settings.database_url, pool_size=len(QUEUES) * settings.execution_concurrency
            )
            stack.push_async_callback(execution_engine.dispose)
            datasource = await AsyncSQLAlchemyDatasource.create(
                database_url=settings.database_url, engine=execution_engine, schema=SCHEMA
            )
            stack.callback(client.destroy)
            stack.push_async_callback(Execution.stop)
            await Execution(
                runtime=runtime, datasource=datasource, concurrency=settings.execution_concurrency
            ).start(schedules=self.declared.schedules)

            async with runtime.session_factory() as db:
                await store.append(
                    db=db,
                    events=[TanukiStarted(version=self.version, key=f"{TanukiStarted.type}:{self.version}")],
                )
                await db.commit()

            try:
                yield {
                    "session_factory": runtime.session_factory,
                    "migration_heads": read_migration_heads(),
                    "runtime": runtime,
                }
            finally:
                logger.info("tanuki stopped", extra={"version": self.version})

        await engine.dispose()
