from dataclasses import dataclass

from sqlalchemy.ext.asyncio import AsyncEngine, AsyncSession, async_sessionmaker

from tanuki.lib.hooks import HookRegistry
from tanuki.lib.registry import PluginRegistry
from tanuki.lib.settings import TanukiSettings
from tanuki.lib.skills import GlobalSkills
from tanuki.proto import WorkspaceProtocol
from tanuki.services.archive import EventArchive
from tanuki.services.events import EventStore
from tanuki.services.model_catalog import ModelCatalog


@dataclass(frozen=True)
class TanukiRuntime:
    version: str
    settings: TanukiSettings
    engine: AsyncEngine
    session_factory: async_sessionmaker[AsyncSession]
    models: ModelCatalog
    workspace: WorkspaceProtocol
    archive: EventArchive | None
    event_store: EventStore
    plugin_registry: PluginRegistry
    hooks: HookRegistry
    skills: GlobalSkills
