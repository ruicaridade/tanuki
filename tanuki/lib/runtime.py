from dataclasses import dataclass
from typing import TYPE_CHECKING

from sqlalchemy.ext.asyncio import AsyncEngine, AsyncSession, async_sessionmaker

from tanuki.lib.events import EventSink, EventStore
from tanuki.lib.hooks import HookRegistry
from tanuki.lib.model_catalog import ModelCatalog
from tanuki.lib.registry import PluginRegistry
from tanuki.lib.settings import TanukiSettings
from tanuki.lib.skills import GlobalSkills
from tanuki.proto import WorkspaceProtocol

if TYPE_CHECKING:
    from tanuki.lib.providers import ServiceScope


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
    plugin_registry: PluginRegistry
    hooks: HookRegistry
    skills: GlobalSkills
    service_scope: type[ServiceScope]

    def services(self, events: EventSink) -> ServiceScope:
        return self.service_scope(runtime=self, events=events)
