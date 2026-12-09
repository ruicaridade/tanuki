from typing import Annotated

from fastapi import Depends
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.database import CurrentDatabaseState, Database
from tanuki.lib.runtime import TanukiRuntime
from tanuki.lib.state import CurrentRuntime
from tanuki.models.bot import Bot
from tanuki.proto import BotConversationProtocol, BotRegistryProtocol, SubscriptionManageProtocol
from tanuki.schema.bot import BotName
from tanuki.services.bot import BotService
from tanuki.services.bot_conversation import BotConversationService
from tanuki.services.events import EventSink
from tanuki.services.health import HealthService
from tanuki.services.subscription import SubscriptionService
from tanuki.services.transcripts import TranscriptStore
from tanuki.tools.base import Tool
from tanuki.tools.bot_builder import BotBuilderTool
from tanuki.tools.browser import BrowserTool
from tanuki.tools.memory import MemoryTool
from tanuki.tools.profile import ProfileTool
from tanuki.tools.subscription import SubscriptionTool
from tanuki.tools.toolbox import Toolbox


def build_bot_service(db: AsyncSession, runtime: TanukiRuntime, events: EventSink) -> BotService:
    return BotService(db=db, events=events, default_model_id=runtime.settings.default_model_id)


def build_subscriptions(db: AsyncSession, runtime: TanukiRuntime) -> SubscriptionService:
    return SubscriptionService(db=db, catalog=runtime.plugin_registry)


def build_conversation(db: AsyncSession, runtime: TanukiRuntime, events: EventSink) -> BotConversationService:
    registry = build_bot_service(db=db, runtime=runtime, events=events)
    subscriptions = build_subscriptions(db=db, runtime=runtime)
    transcripts = TranscriptStore(db=db)
    core: list[Tool] = [
        BotBuilderTool(
            db=db,
            registry=registry,
            default_model_id=runtime.settings.default_model_id,
        ),
        ProfileTool(db=db, registry=registry),
        SubscriptionTool(db=db, subscriptions=subscriptions, catalog=runtime.plugin_registry),
        MemoryTool(transcripts=transcripts),
        BrowserTool(),
    ]
    plugins = [
        tool
        for plugin in runtime.plugin_registry.plugins.values()
        for tool in plugin.tools(db=db, runtime=runtime)
    ]
    return BotConversationService(
        models=runtime.models,
        sandbox=runtime.sandbox,
        browser=runtime.browser,
        transcripts=transcripts,
        tools=Toolbox(tools=[*core, *plugins]),
        subscriptions=subscriptions,
        events=events,
        turn_timeout=runtime.settings.turn_timeout,
        request_limit=runtime.settings.turn_request_limit,
    )


def get_health_service(db: Database, state: CurrentDatabaseState) -> HealthService:
    return HealthService(db=db, migration_heads=state["migration_heads"])


def get_event_sink(db: Database, runtime: CurrentRuntime) -> EventSink:
    return EventSink(db=db, store=runtime.event_store)


HealthDep = Annotated[HealthService, Depends(get_health_service)]
EventSinkDep = Annotated[EventSink, Depends(get_event_sink)]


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
