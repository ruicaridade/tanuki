from typing import Annotated

from fastapi import Depends, Request
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.identity import AdminRequiredError, UnauthenticatedError
from tanuki.lib.agent import AgentFactory
from tanuki.lib.database import CurrentDatabaseState, Database
from tanuki.lib.events import EventSink
from tanuki.lib.runtime import TanukiRuntime
from tanuki.lib.secrets import SecretSeal
from tanuki.lib.state import CurrentRuntime
from tanuki.lib.turn_history import TurnHistory
from tanuki.models.bot import Bot
from tanuki.models.user import User
from tanuki.proto import (
    BotAccessProtocol,
    BotConversationProtocol,
    BotRegistryProtocol,
    BotSkillProtocol,
    ConnectionManageProtocol,
    SubscriptionManageProtocol,
)
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.bot import BotName
from tanuki.services.access import BotAccessService
from tanuki.services.bot import BotService
from tanuki.services.bot_message import BotMessageService
from tanuki.services.bot_skill import BotSkillService
from tanuki.services.bot_turn import BotTurnService
from tanuki.services.connection import ConnectionService
from tanuki.services.health import HealthService
from tanuki.services.identity import IdentityService
from tanuki.services.reactions import ReactionService
from tanuki.services.subscription import SubscriptionService
from tanuki.tools.base import Tool
from tanuki.tools.bot_builder import BotBuilderTool
from tanuki.tools.connection import ConnectionTool
from tanuki.tools.profile import ProfileTool
from tanuki.tools.skill import SkillTool
from tanuki.tools.subscription import SubscriptionTool


def build_bot_service(db: AsyncSession, runtime: TanukiRuntime, events: EventSink) -> BotService:
    return BotService(db=db, events=events, models=runtime.models, tools=runtime.plugin_registry.bot_tools)


def build_subscriptions(db: AsyncSession, runtime: TanukiRuntime, events: EventSink) -> SubscriptionService:
    return SubscriptionService(db=db, events=events, catalog=runtime.plugin_registry)


def build_access(db: AsyncSession, runtime: TanukiRuntime, events: EventSink) -> BotAccessService:
    return BotAccessService(db=db, events=events, admin_emails=runtime.settings.admin_emails)


def build_identities(db: AsyncSession, runtime: TanukiRuntime, events: EventSink) -> IdentityService:
    return IdentityService(db=db, events=events, admin_emails=runtime.settings.admin_emails)


def build_connections(db: AsyncSession, runtime: TanukiRuntime, events: EventSink) -> ConnectionService:
    return ConnectionService(
        db=db,
        events=events,
        secrets=SecretSeal(key=runtime.settings.secret_key),
        integrations=runtime.plugin_registry.integrations,
        admin_emails=runtime.settings.admin_emails,
    )


def build_skills(db: AsyncSession, runtime: TanukiRuntime, events: EventSink) -> BotSkillService:
    return BotSkillService(db=db, events=events, reserved=runtime.skills.names)


def build_turn(db: AsyncSession, runtime: TanukiRuntime, events: EventSink) -> BotTurnService:
    registry = build_bot_service(db=db, runtime=runtime, events=events)
    skills = build_skills(db=db, runtime=runtime, events=events)
    subscriptions = build_subscriptions(db=db, runtime=runtime, events=events)
    access = build_access(db=db, runtime=runtime, events=events)
    connections = build_connections(db=db, runtime=runtime, events=events)
    core: list[Tool] = [
        BotBuilderTool(
            db=db,
            registry=registry,
            access=access,
            models=runtime.models,
            tools=runtime.plugin_registry.bot_tools,
        ),
        ProfileTool(db=db, registry=registry),
        SkillTool(skills=skills),
        SubscriptionTool(db=db, subscriptions=subscriptions, catalog=runtime.plugin_registry),
        ConnectionTool(registry=registry, access=access, connections=connections),
    ]
    return BotTurnService(
        agents=AgentFactory(
            tools=core,
            access=access,
            workspace=runtime.workspace,
            skill_directories=runtime.skills.directories,
        ),
        db=db,
        models=runtime.models,
        workspace=runtime.workspace,
        plugins=runtime.plugin_registry,
        connections=connections,
        skills=skills,
        turn_timeout=runtime.settings.turn_timeout,
        request_limit=runtime.settings.turn_request_limit,
    )


def get_health_service(db: Database, state: CurrentDatabaseState, runtime: CurrentRuntime) -> HealthService:
    return HealthService(
        db=db, migration_heads=state["migration_heads"], check_timeout=runtime.settings.health_check_timeout
    )


def get_event_sink(db: Database, runtime: CurrentRuntime) -> EventSink:
    return EventSink(db=db, store=runtime.event_store)


EventSinkDep = Annotated[EventSink, Depends(get_event_sink)]


def get_identities(db: Database, runtime: CurrentRuntime, events: EventSinkDep) -> IdentityService:
    return build_identities(db=db, runtime=runtime, events=events)


def get_access(db: Database, runtime: CurrentRuntime, events: EventSinkDep) -> BotAccessProtocol:
    return build_access(db=db, runtime=runtime, events=events)


HealthDep = Annotated[HealthService, Depends(get_health_service)]
IdentityDep = Annotated[IdentityService, Depends(get_identities)]
AccessDep = Annotated[BotAccessProtocol, Depends(get_access)]


async def get_current_user(request: Request, runtime: CurrentRuntime, identities: IdentityDep) -> User:
    for source in runtime.plugin_registry.identity_sources:
        verified = await source.identify(request=request)

        if verified is not None:
            return await identities.resolve(identity=verified)

    raise UnauthenticatedError


CurrentUser = Annotated[User, Depends(get_current_user)]


async def get_admin_user(user: CurrentUser, identities: IdentityDep) -> User:
    if not identities.is_admin(user=user):
        raise AdminRequiredError

    return user


AdminUser = Annotated[User, Depends(get_admin_user)]


def get_bot_registry(db: Database, runtime: CurrentRuntime, events: EventSinkDep) -> BotRegistryProtocol:
    return build_bot_service(db=db, runtime=runtime, events=events)


def get_subscriptions(
    db: Database, runtime: CurrentRuntime, events: EventSinkDep
) -> SubscriptionManageProtocol:
    return build_subscriptions(db=db, runtime=runtime, events=events)


def get_bot_conversation(db: Database, events: EventSinkDep) -> BotConversationProtocol:
    return BotMessageService(db=db, events=events, history=TurnHistory(catalog=events.store.catalog))


def get_connections(db: Database, runtime: CurrentRuntime, events: EventSinkDep) -> ConnectionManageProtocol:
    return build_connections(db=db, runtime=runtime, events=events)


def get_skills(db: Database, runtime: CurrentRuntime, events: EventSinkDep) -> BotSkillProtocol:
    return build_skills(db=db, runtime=runtime, events=events)


BotRegistryDep = Annotated[BotRegistryProtocol, Depends(get_bot_registry)]
SkillDep = Annotated[BotSkillProtocol, Depends(get_skills)]
ConnectionDep = Annotated[ConnectionManageProtocol, Depends(get_connections)]
SubscriptionDep = Annotated[SubscriptionManageProtocol, Depends(get_subscriptions)]
BotConversationDep = Annotated[BotConversationProtocol, Depends(get_bot_conversation)]


async def get_current_bot(name: BotName, registry: BotRegistryDep) -> Bot:
    return await registry.get_bot(name=name)


CurrentBot = Annotated[Bot, Depends(get_current_bot)]


async def get_usable_bot(bot: CurrentBot, user: CurrentUser, access: AccessDep) -> Bot:
    await access.require(bot=bot, user_id=user.id, level=BotAccessLevel.USE)
    return bot


async def get_editable_bot(bot: CurrentBot, user: CurrentUser, access: AccessDep) -> Bot:
    await access.require(bot=bot, user_id=user.id, level=BotAccessLevel.EDIT)
    return bot


async def get_owned_bot(bot: CurrentBot, user: CurrentUser, access: AccessDep) -> Bot:
    await access.require(bot=bot, user_id=user.id, level=BotAccessLevel.OWNER)
    return bot


UsableBot = Annotated[Bot, Depends(get_usable_bot)]
EditableBot = Annotated[Bot, Depends(get_editable_bot)]
OwnedBot = Annotated[Bot, Depends(get_owned_bot)]


def get_reactions(db: Database, runtime: CurrentRuntime, events: EventSinkDep) -> ReactionService:
    return ReactionService(db=db, events=events, hooks=runtime.hooks)


ReactionDep = Annotated[ReactionService, Depends(get_reactions)]
