from collections.abc import Mapping
from typing import ClassVar, override

from fastapi import APIRouter, Depends

from tanuki.lib.dependencies import get_admin_user
from tanuki.lib.plugin import Plugin, RouterHost
from tanuki.plugins.dashboard.proto import DashboardRoutes
from tanuki.plugins.dashboard.router import router
from tanuki.routers import bots as bot_routes
from tanuki.routers import connections as connection_routes


class DashboardPlugin(RouterHost):
    name: ClassVar[str] = "dashboard"

    def __init__(self, management: tuple[APIRouter, ...] = ()) -> None:
        self.management = management

    @override
    def routers(self) -> list[APIRouter]:
        admin = APIRouter(dependencies=[Depends(get_admin_user)], include_in_schema=False)
        admin.include_router(connection_routes.router)
        admin.include_router(bot_routes.connection_router, prefix="/bots")
        for extension in self.management:
            admin.include_router(extension)
        files = APIRouter(include_in_schema=False)
        files.include_router(bot_routes.skill_files, prefix="/bots")
        return [router, admin, files]

    @override
    def collect_routers(self, plugins: Mapping[str, Plugin]) -> list[APIRouter]:
        shared = APIRouter(include_in_schema=False)
        explicit = {router.prefix for router in self.management if router.prefix}
        for plugin in plugins.values():
            if isinstance(plugin, DashboardRoutes) and f"/{plugin.name}" not in explicit:
                shared.include_router(plugin.dashboard_router())
        return [shared]
