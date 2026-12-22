from dataclasses import dataclass
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from fastapi import FastAPI
    from sqlalchemy.ext.asyncio import AsyncEngine, AsyncSession, async_sessionmaker

    from tanuki.lib.events import EventStore
    from tanuki.lib.hooks import HookRegistry
    from tanuki.lib.model_catalog import ModelCatalog
    from tanuki.lib.registry import PluginRegistry
    from tanuki.lib.resources import Resources
    from tanuki.lib.schedules import CronScheduler
    from tanuki.lib.settings import TanukiSettings
    from tanuki.lib.skills import GlobalSkills


@dataclass(frozen=True, kw_only=True)
class PluginContext:
    version: str
    settings: TanukiSettings
    models: ModelCatalog
    event_store: EventStore
    scheduler: CronScheduler
    plugin_registry: PluginRegistry
    skills: GlobalSkills
    resources: Resources


@dataclass(frozen=True, kw_only=True)
class TanukiContext(PluginContext):
    migration_heads: frozenset[str]
    engine: AsyncEngine
    session_factory: async_sessionmaker[AsyncSession]
    hooks: HookRegistry
    app: FastAPI
