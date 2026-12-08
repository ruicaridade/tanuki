from dataclasses import dataclass

from sqlalchemy.ext.asyncio import AsyncEngine, AsyncSession, async_sessionmaker

from tanuki.lib.registry import PluginRegistry
from tanuki.lib.settings import TanukiSettings
from tanuki.proto.agent import BrowserProtocol, ModelCatalogProtocol, SandboxProtocol
from tanuki.proto.event import ColdStorageProtocol, EventLookupProtocol, EventStoreProtocol


@dataclass(frozen=True)
class TanukiRuntime:
    version: str
    settings: TanukiSettings
    engine: AsyncEngine
    session_factory: async_sessionmaker[AsyncSession]
    models: ModelCatalogProtocol
    sandbox: SandboxProtocol
    browser: BrowserProtocol
    cold_storage: ColdStorageProtocol | None
    event_store: EventStoreProtocol
    event_lookup: EventLookupProtocol
    plugin_registry: PluginRegistry
