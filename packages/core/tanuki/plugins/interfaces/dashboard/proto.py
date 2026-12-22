from abc import abstractmethod
from typing import Protocol, runtime_checkable

from fastapi import APIRouter

from tanuki.plugins.interfaces.dashboard.schema import DashboardAssets


@runtime_checkable
class DashboardRoutes(Protocol):
    @abstractmethod
    def dashboard_router(self) -> APIRouter: ...


@runtime_checkable
class DashboardFrontend(Protocol):
    @abstractmethod
    def dashboard_assets(self) -> DashboardAssets: ...
