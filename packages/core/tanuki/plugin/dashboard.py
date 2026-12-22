from abc import abstractmethod
from dataclasses import dataclass
from pathlib import Path
from typing import Protocol, runtime_checkable

from fastapi import APIRouter


@dataclass(frozen=True)
class DashboardAssets:
    directory: Path
    admin_only: bool = False


@runtime_checkable
class DashboardRoutes(Protocol):
    @abstractmethod
    def dashboard_router(self) -> APIRouter: ...


@runtime_checkable
class DashboardFrontend(Protocol):
    @abstractmethod
    def dashboard_assets(self) -> DashboardAssets: ...
