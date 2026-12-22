import logging
from collections.abc import AsyncGenerator, Sequence
from contextlib import AsyncExitStack, asynccontextmanager
from pathlib import Path
from uuid import uuid7

import uvicorn
from dbos import AsyncSQLAlchemyDatasource
from fastapi import FastAPI

from tanuki.hooks.bots import BotHooks
from tanuki.hooks.notices import NoticeHooks
from tanuki.hooks.subscriptions import SubscriptionHooks
from tanuki.hooks.turns import TurnHooks
from tanuki.lib.access_log import SecretQueryFilter
from tanuki.lib.context import TanukiContext
from tanuki.lib.database import create_engine, create_session_factory
from tanuki.lib.engine.events import EventStore
from tanuki.lib.engine.execution import SCHEMA, Execution, configure
from tanuki.lib.engine.hooks import DeclaredHooks, HookRegistry, HookSource
from tanuki.lib.engine.queue import QUEUES, HookQueue
from tanuki.lib.engine.schedules import CronScheduler
from tanuki.lib.engine.shutdown import Shutdown
from tanuki.lib.logs import configure_logging
from tanuki.lib.mcp.integration import mcp_integration
from tanuki.lib.migrations import read_migration_heads, upgrade
from tanuki.lib.settings import TanukiSettings
from tanuki.lib.skills import load_global_skills
from tanuki.lib.state import TanukiState
from tanuki.lib.tracing import configure_telemetry
from tanuki.lib.turns.model_catalog import ModelCatalog
from tanuki.plugin.base import Plugin
from tanuki.plugin.discovery import load_plugins
from tanuki.plugin.registry import PluginRegistry
from tanuki.plugin.resources import Resources
from tanuki.plugin.roles import RouterHost
from tanuki.proto import SubscriptionMatchProtocol
from tanuki.routers import bots, connections, events, health, mcp, subscriptions, users
from tanuki.routers.errors import register_error_handlers
from tanuki.schema.events.tanuki import TanukiStarted
from tanuki.services.subscription_matcher import SubscriptionMatcher

BODY_LIMIT = 1024 * 1024

logger = logging.getLogger(__name__)


class Tanuki:
    def __init__(
        self,
        settings: TanukiSettings | None = None,
        skill_directories: Sequence[Path] = (),
        *,
        plugins: Sequence[str] | None = None,
        subscription_matcher: SubscriptionMatchProtocol | None = None,
    ) -> None:
        self.settings = settings or TanukiSettings()
        self.skill_directories = tuple(skill_directories)
        self.version = self.settings.version or f"dev-{uuid7().hex}"
        self.registry = PluginRegistry()
        self.declared = DeclaredHooks()
        subscriptions = SubscriptionHooks(
            catalog=self.registry, matcher=subscription_matcher or SubscriptionMatcher()
        )
        self.core = (BotHooks(), subscriptions, TurnHooks(), NoticeHooks())
        self.hooks = HookRegistry(sources=[self.declared, subscriptions])

        for hooks in self.core:
            self.declared.add(hooks=hooks)

        for plugin in load_plugins(names=self.settings.plugins if plugins is None else plugins):
            self.register(plugin=plugin)
        for deployment in self.settings.mcp_servers:
            self.register(plugin=mcp_integration(deployment=deployment))

    def register(self, plugin: Plugin) -> None:
        self.registry.register(plugin=plugin)
        self.declared.add(hooks=plugin)
        if isinstance(plugin, HookSource):
            self.hooks.sources.append(plugin)

    def api(self) -> FastAPI:
        app = FastAPI(title="Tanuki", version=self.version, lifespan=self._lifespan, max_body_size=BODY_LIMIT)
        app.include_router(health.router)
        app.include_router(mcp.router)
        app.include_router(users.router)
        app.include_router(bots.router)
        app.include_router(subscriptions.router)
        app.include_router(connections.router)
        app.include_router(events.router)

        for plugin in self.registry.plugins.values():
            routers = plugin.routers()
            if isinstance(plugin, RouterHost):
                routers.extend(plugin.collect_routers(plugins=self.registry.plugins))
            for router in routers:
                app.include_router(router, prefix=f"/plugins/{plugin.name}")

        register_error_handlers(app=app)
        return app

    def migrate(self) -> None:
        upgrade(database_url=self.settings.database_url, plugins=[*self.registry.plugins.values()])

    def run(self) -> None:
        configure_logging()
        configure_telemetry(version=self.version)
        logging.getLogger("uvicorn.access").addFilter(SecretQueryFilter())
        uvicorn.run(self.api(), host=self.settings.host, port=self.settings.port, loop="uvloop")

    @asynccontextmanager
    async def _lifespan(self, app: FastAPI) -> AsyncGenerator[TanukiState]:
        settings = self.settings
        skills = await load_global_skills(
            directories=self.skill_directories, plugins=self.registry.plugins.values()
        )
        engine = create_engine(url=settings.database_url)
        client = configure(database_url=settings.database_url)

        async with AsyncExitStack() as stack:
            stack.push_async_callback(engine.dispose)
            models = ModelCatalog(
                runtimes=self.registry.runtimes,
                default_model_id=settings.default_model_id,
            )
            store = EventStore(
                matcher=self.hooks, queue=HookQueue(client=client), catalog=self.registry.events
            )
            tanuki = TanukiContext(
                version=self.version,
                settings=settings,
                engine=engine,
                migration_heads=read_migration_heads(plugins=[*self.registry.plugins.values()]),
                session_factory=create_session_factory(engine=engine),
                models=models,
                event_store=store,
                scheduler=CronScheduler(client=client),
                plugin_registry=self.registry,
                hooks=self.hooks,
                skills=skills,
                resources=Resources(),
                app=app,
            )

            for hooks in self.core:
                hooks.bind(tanuki=tanuki)

            for plugin in self.registry.plugins.values():
                plugin.bind(tanuki=tanuki)
                started = await stack.enter_async_context(plugin.lifespan(tanuki=tanuki))
                if started is not None:
                    tanuki.resources.add(resource=started)

            execution_engine = create_engine(
                url=settings.database_url, pool_size=len(QUEUES) * settings.execution_concurrency
            )
            stack.push_async_callback(execution_engine.dispose)
            datasource = await AsyncSQLAlchemyDatasource.create(
                database_url=settings.database_url, engine=execution_engine, schema=SCHEMA
            )
            stack.callback(client.destroy)
            shutdown = Shutdown(runtimes=self.registry.runtimes)
            stack.push_async_callback(shutdown.finish)
            await Execution(
                tanuki=tanuki, datasource=datasource, concurrency=settings.execution_concurrency
            ).start(schedules=self.declared.schedules)

            async with tanuki.session_factory() as db:
                await store.append(
                    db=db,
                    events=[TanukiStarted(version=self.version, key=f"{TanukiStarted.type}:{self.version}")],
                )
                await db.commit()

            try:
                async with shutdown.listen():
                    yield {"tanuki": tanuki}
            finally:
                logger.info("tanuki stopped", extra={"version": self.version})
