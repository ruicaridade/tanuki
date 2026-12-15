from abc import abstractmethod
from typing import Protocol, runtime_checkable

from fastapi import APIRouter

from tanuki.models.user import User
from tanuki.plugins.dashboard.schema import WorkspaceDetail


class DashboardProtocol(Protocol):
    @abstractmethod
    async def workspace(self, user: User) -> WorkspaceDetail: ...


@runtime_checkable
class DashboardRoutes(Protocol):
    @abstractmethod
    def dashboard_router(self) -> APIRouter: ...
