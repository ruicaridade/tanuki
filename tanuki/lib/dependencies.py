from typing import Annotated

from fastapi import Depends
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.database import CurrentDatabaseState, Database
from tanuki.lib.harness import CurrentRuntime
from tanuki.lib.runtime import TanukiRuntime
from tanuki.lib.skills import SKILL_NAMES
from tanuki.models.bot import Bot
from tanuki.proto.bot import BotConversationProtocol, BotRegistryProtocol
from tanuki.proto.event import EventSinkProtocol
from tanuki.proto.health import HealthProbeProtocol
from tanuki.proto.subscription import SubscriptionManageProtocol
from tanuki.schema.bot import BotName
from tanuki.services.bot import BotService
from tanuki.services.bot_conversation import BotConversationService
from tanuki.services.event_sinks.store import StoreEventSink
from tanuki.services.harness_provisioners.agentcore import AgentCoreHarnessProvisioner
from tanuki.services.harness_runners.agentcore import AgentCoreHarnessRunner
from tanuki.services.health import HealthService
from tanuki.services.subscription import SubscriptionService
from tanuki.tools.base import Tool
from tanuki.tools.bot_builder import BotBuilderTool
from tanuki.tools.profile import ProfileTool
from tanuki.tools.subscription import SubscriptionTool
from tanuki.tools.toolbox import Toolbox


def build_bot_service(db: AsyncSession, runtime: TanukiRuntime, events: EventSinkProtocol) -> BotService:
    settings = runtime.settings
    provisioner = AgentCoreHarnessProvisioner(
        client=runtime.control_client,
        logs=runtime.logs_client,
        execution_role_arn=settings.harness_role_arn,
        default_model_id=settings.default_model_id,
        default_model_request_fields=settings.default_model_request_fields,
    )
    return BotService(
        db=db, provisioner=provisioner, events=events, default_model_id=settings.default_model_id
    )


def build_subscriptions(db: AsyncSession, runtime: TanukiRuntime) -> SubscriptionService:
    return SubscriptionService(db=db, catalog=runtime.plugin_registry)


def build_conversation(
    db: AsyncSession, runtime: TanukiRuntime, events: EventSinkProtocol
) -> BotConversationService:
    registry = build_bot_service(db=db, runtime=runtime, events=events)
    subscriptions = build_subscriptions(db=db, runtime=runtime)
    core: list[Tool] = [
        BotBuilderTool(
            db=db,
            registry=registry,
            default_model_id=runtime.settings.default_model_id,
        ),
        ProfileTool(db=db, registry=registry),
        SubscriptionTool(db=db, subscriptions=subscriptions, catalog=runtime.plugin_registry),
    ]
    plugins = [
        tool
        for plugin in runtime.plugin_registry.plugins.values()
        for tool in plugin.tools(db=db, runtime=runtime)
    ]
    skill_store = runtime.skill_store
    return BotConversationService(
        registry=registry,
        turns=AgentCoreHarnessRunner(
            client=runtime.harness_client, skills=[] if skill_store is None else skill_store.locations()
        ),
        tools=Toolbox(tools=[*core, *plugins]),
        subscriptions=subscriptions,
        events=events,
        skills=[] if skill_store is None else list(SKILL_NAMES),
    )


def get_health_service(db: Database, state: CurrentDatabaseState) -> HealthProbeProtocol:
    return HealthService(db=db, migration_heads=state["migration_heads"])


def get_event_sink(db: Database, runtime: CurrentRuntime) -> EventSinkProtocol:
    return StoreEventSink(db=db, store=runtime.event_store)


HealthProbeDep = Annotated[HealthProbeProtocol, Depends(get_health_service)]
EventSinkDep = Annotated[EventSinkProtocol, Depends(get_event_sink)]


def get_bot_registry(db: Database, runtime: CurrentRuntime, events: EventSinkDep) -> BotRegistryProtocol:
    return build_bot_service(db=db, runtime=runtime, events=events)


def get_subscriptions(db: Database, runtime: CurrentRuntime) -> SubscriptionManageProtocol:
    return build_subscriptions(db=db, runtime=runtime)


def get_bot_conversation(
    db: Database, runtime: CurrentRuntime, events: EventSinkDep
) -> BotConversationProtocol:
    return build_conversation(db=db, runtime=runtime, events=events)


BotRegistryDep = Annotated[BotRegistryProtocol, Depends(get_bot_registry)]
SubscriptionDep = Annotated[SubscriptionManageProtocol, Depends(get_subscriptions)]
BotConversationDep = Annotated[BotConversationProtocol, Depends(get_bot_conversation)]


async def get_current_bot(name: BotName, registry: BotRegistryDep) -> Bot:
    return await registry.get_bot(name=name)


CurrentBot = Annotated[Bot, Depends(get_current_bot)]
