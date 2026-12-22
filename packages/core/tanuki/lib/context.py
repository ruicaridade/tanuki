from collections.abc import Mapping
from dataclasses import dataclass
from typing import TYPE_CHECKING

if TYPE_CHECKING:
    from fastapi import FastAPI
    from sqlalchemy.ext.asyncio import AsyncEngine, AsyncSession, async_sessionmaker

    from tanuki.lib.engine.events import EventStore
    from tanuki.lib.engine.hooks import HookRegistry
    from tanuki.lib.engine.schedules import CronScheduler
    from tanuki.lib.settings import TanukiSettings
    from tanuki.lib.skills import GlobalSkills
    from tanuki.lib.turns.model_catalog import ModelCatalog
    from tanuki.plugin.registry import PluginRegistry
    from tanuki.plugin.resources import Resources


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
    migration_heads: Mapping[str, frozenset[str]]
    engine: AsyncEngine
    session_factory: async_sessionmaker[AsyncSession]
    hooks: HookRegistry
    app: FastAPI
