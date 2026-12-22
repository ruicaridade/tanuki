from typing import ClassVar, override

from fastapi import APIRouter

from tanuki.plugin.base import Plugin
from tanuki.plugins.interfaces.activity.router import router


class ActivityPlugin(Plugin):
    name: ClassVar[str] = "activity"

    @override
    def routers(self) -> list[APIRouter]:
        return [router]

    def dashboard_router(self) -> APIRouter:
        return router
