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
from pydantic_ai.providers.bedrock import BedrockProvider

from tanuki.hooks.archive import ArchiveHooks
from tanuki.hooks.bots import BotHooks
from tanuki.hooks.subscriptions import SubscriptionHooks
from tanuki.hooks.turns import TurnHooks
from tanuki.lib.access_log import SecretQueryFilter
from tanuki.lib.database import create_engine, create_session_factory
from tanuki.lib.dispatcher import Dispatcher
from tanuki.lib.hooks import DeclaredHooks, HookRegistry
from tanuki.lib.logs import configure_logging
from tanuki.lib.migrations import read_migration_heads
from tanuki.lib.plugin import Plugin
from tanuki.lib.registry import PluginRegistry
from tanuki.lib.runtime import TanukiRuntime
from tanuki.lib.scheduler import Scheduler
from tanuki.lib.settings import TanukiSettings
from tanuki.lib.state import TanukiState
from tanuki.lib.tracing import configure_tracing
from tanuki.routers import bots, events, health, subscriptions
from tanuki.routers.errors import register_error_handlers
from tanuki.schema.events.tanuki import TanukiStarted
from tanuki.services.archive import EventArchive
from tanuki.services.events import EventStore
from tanuki.services.model_catalog import BedrockModelCatalog
from tanuki.services.sandbox import CodeInterpreterSandbox

LEASE_TURNS = 2

logger = logging.getLogger(__name__)


class Tanuki:
    def __init__(self, settings: TanukiSettings | None = None) -> None:
        self.settings = settings or TanukiSettings()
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
            agentcore_client = await stack.enter_async_context(
                aws_session.create_client(
                    "bedrock-agentcore",
                    region_name=settings.aws_region,
                    config=AioConfig(read_timeout=settings.turn_timeout),
                ),
            )
            archive = (
                None
                if settings.archive_bucket is None
                else EventArchive(
                    client=await stack.enter_async_context(
                        aws_session.create_client(
                            "s3",
                            region_name=settings.archive_region,
                            endpoint_url=settings.archive_endpoint_url,
                        ),
                    ),
                    bucket=settings.archive_bucket,
                )
            )

            models = BedrockModelCatalog(
                provider=BedrockProvider(
                    region_name=settings.aws_region, aws_read_timeout=settings.model_read_timeout
                ),
                default_model_id=settings.default_model_id,
                default_request_fields=settings.default_model_request_fields,
            )
            sandbox = CodeInterpreterSandbox(
                client=agentcore_client,
                identifier=settings.code_interpreter_id,
                timeout=settings.sandbox_timeout,
            )
            store = EventStore(
                matcher=self.hooks,
                lease=timedelta(seconds=settings.turn_timeout * LEASE_TURNS),
                claim_lock_key=settings.claim_lock_key,
            )
            runtime = TanukiRuntime(
                version=self.version,
                settings=settings,
                engine=engine,
                session_factory=create_session_factory(engine=engine),
                models=models,
                sandbox=sandbox,
                archive=archive,
                event_store=store,
                plugin_registry=self.registry,
                hooks=self.hooks,
            )

            for hooks in self.core:
                hooks.bind(runtime=runtime)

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
                asyncio.create_task(
                    Scheduler(runtime=runtime, schedules=self.declared.schedules).run(stopping=stopping)
                ),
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
