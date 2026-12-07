from dataclasses import dataclass
from typing import TYPE_CHECKING

from sqlalchemy.ext.asyncio import AsyncEngine, AsyncSession, async_sessionmaker

from tanuki.lib.registry import PluginRegistry
from tanuki.lib.settings import TanukiSettings
from tanuki.proto.event import ColdStorageProtocol, EventLookupProtocol, EventStoreProtocol
from tanuki.proto.skill import SkillStoreProtocol

if TYPE_CHECKING:
    from types_aiobotocore_bedrock_agentcore import BedrockAgentCoreClient
    from types_aiobotocore_bedrock_agentcore_control import BedrockAgentCoreControlClient
    from types_aiobotocore_logs import CloudWatchLogsClient


@dataclass(frozen=True)
class TanukiRuntime:
    version: str
    settings: TanukiSettings
    engine: AsyncEngine
    session_factory: async_sessionmaker[AsyncSession]
    harness_client: BedrockAgentCoreClient
    control_client: BedrockAgentCoreControlClient
    logs_client: CloudWatchLogsClient
    cold_storage: ColdStorageProtocol | None
    skill_store: SkillStoreProtocol | None
    event_store: EventStoreProtocol
    event_lookup: EventLookupProtocol
    plugin_registry: PluginRegistry
