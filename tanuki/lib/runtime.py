from dataclasses import dataclass
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from fastapi import FastAPI
    from sqlalchemy.ext.asyncio import AsyncEngine, AsyncSession, async_sessionmaker

    from tanuki.lib.events import EventStore
    from tanuki.lib.hooks import HookRegistry
    from tanuki.lib.model_catalog import ModelCatalog
    from tanuki.lib.registry import PluginRegistry
    from tanuki.lib.schedules import CronScheduler
    from tanuki.lib.settings import TanukiSettings
    from tanuki.lib.skills import GlobalSkills
    from tanuki.proto import WorkspaceProtocol


@dataclass(frozen=True)
class TanukiRuntime:
    version: str
    settings: TanukiSettings
    migration_heads: frozenset[str]
    engine: AsyncEngine
    session_factory: async_sessionmaker[AsyncSession]
    models: ModelCatalog
    workspace: WorkspaceProtocol
    event_store: EventStore
    scheduler: CronScheduler
    plugin_registry: PluginRegistry
    hooks: HookRegistry
    skills: GlobalSkills
    app: FastAPI
