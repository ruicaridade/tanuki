from collections.abc import AsyncGenerator, Mapping
from contextlib import asynccontextmanager
from typing import ClassVar, override

from fastapi import APIRouter, Depends

from tanuki.lib.context import PluginContext
from tanuki.lib.dependencies import get_admin_user
from tanuki.plugin.base import Plugin
from tanuki.plugin.roles import RouterHost
from tanuki.plugins.interfaces.dashboard.assets import Bundle, load_bundles
from tanuki.plugins.interfaces.dashboard.proto import DashboardRoutes
from tanuki.plugins.interfaces.dashboard.router import extension_routes, router
from tanuki.routers import bots as bot_routes
from tanuki.routers import connections as connection_routes


class DashboardPlugin(RouterHost):
    name: ClassVar[str] = "dashboard"

    def __init__(self, management: tuple[APIRouter, ...] = ()) -> None:
        self.management = management
        self.bundles: dict[str, Bundle] = {}

    @asynccontextmanager
    @override
    async def lifespan(self, tanuki: PluginContext) -> AsyncGenerator[None]:
        self.bundles.update(await load_bundles(plugins=tanuki.plugin_registry.plugins))
        try:
            yield
        finally:
            self.bundles.clear()

    @override
    def routers(self) -> list[APIRouter]:
        admin = APIRouter(dependencies=[Depends(get_admin_user)], include_in_schema=False)
        admin.include_router(connection_routes.router)
        admin.include_router(bot_routes.connection_router, prefix="/bots")
        for extension in self.management:
            admin.include_router(extension)
        files = APIRouter(include_in_schema=False)
        files.include_router(bot_routes.skill_files, prefix="/bots")
        return [router, admin, files, extension_routes(bundles=self.bundles)]

    @override
    def collect_routers(self, plugins: Mapping[str, Plugin]) -> list[APIRouter]:
        shared = APIRouter(include_in_schema=False)
        explicit = {router.prefix for router in self.management if router.prefix}
        for plugin in plugins.values():
            if isinstance(plugin, DashboardRoutes) and f"/{plugin.name}" not in explicit:
                shared.include_router(plugin.dashboard_router())
        return [shared]
