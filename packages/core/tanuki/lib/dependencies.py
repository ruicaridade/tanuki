from typing import Annotated

from fastapi import Depends, Request

from tanuki.errors.identity import AdminRequiredError, UnauthenticatedError
from tanuki.lib.secrets import SecretSeal
from tanuki.lib.state import CurrentTanuki, Database, EventSinkDep
from tanuki.models.bot import Bot
from tanuki.models.user import User
from tanuki.plugin.roles import SkillProvider
from tanuki.proto import (
    BotAccessProtocol,
    BotConversationProtocol,
    BotRegistryProtocol,
    BotSkillProtocol,
    ConnectionManageProtocol,
    ConnectionProtocol,
    ConnectionResolverProtocol,
    IdentityProtocol,
    NoticeProtocol,
    SubscriptionManageProtocol,
    TurnHistoryProtocol,
    TurnInputProtocol,
)
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.bot import BotName
from tanuki.services.access import BotAccessService
from tanuki.services.bot import BotService
from tanuki.services.bot_message import BotMessageService
from tanuki.services.bot_skill import BotSkillService
from tanuki.services.bot_turn import BotTurnService
from tanuki.services.connection import ConnectionService
from tanuki.services.failed_hooks import FailedHookService
from tanuki.services.health import HealthService
from tanuki.services.identity import IdentityService
from tanuki.services.notice import NoticeService
from tanuki.services.subscription import SubscriptionService
from tanuki.services.turn_history import TurnHistoryService
from tanuki.services.turn_input import TurnInputService
from tanuki.services.turn_steering import TurnSteeringService
from tanuki.tools.base import Tool
from tanuki.tools.bot_builder import BotBuilderTool
from tanuki.tools.connection import ConnectionTool
from tanuki.tools.profile import ProfileTool
from tanuki.tools.skill import SkillTool
from tanuki.tools.subscription import SubscriptionTool
from tanuki.tools.turn import TurnTools


async def get_health_service(db: Database, tanuki: CurrentTanuki) -> HealthService:
    return HealthService(
        db=db, migration_heads=tanuki.migration_heads, check_timeout=tanuki.settings.health_check_timeout
    )


async def get_identities(db: Database, events: EventSinkDep, tanuki: CurrentTanuki) -> IdentityProtocol:
    return IdentityService(db=db, events=events, admin_emails=tanuki.settings.admin_emails)


IdentityDep = Annotated[IdentityProtocol, Depends(get_identities)]


async def get_access(db: Database, events: EventSinkDep, identities: IdentityDep) -> BotAccessProtocol:
    return BotAccessService(db=db, events=events, identities=identities)


async def get_bot_registry(db: Database, events: EventSinkDep, tanuki: CurrentTanuki) -> BotRegistryProtocol:
    return BotService(db=db, events=events, models=tanuki.models, tools=tanuki.plugin_registry.bot_tools)


async def get_subscriptions(
    db: Database, events: EventSinkDep, tanuki: CurrentTanuki
) -> SubscriptionManageProtocol:
    return SubscriptionService(db=db, events=events, catalog=tanuki.plugin_registry)


async def get_connections(
    db: Database, events: EventSinkDep, tanuki: CurrentTanuki, identities: IdentityDep
) -> ConnectionProtocol:
    return ConnectionService(
        db=db,
        events=events,
        secrets=SecretSeal(key=tanuki.settings.secret_key),
        integrations=tanuki.plugin_registry.integrations,
        identities=identities,
    )


async def get_skills(db: Database, events: EventSinkDep, tanuki: CurrentTanuki) -> BotSkillProtocol:
    providers = [
        plugin for plugin in tanuki.plugin_registry.plugins.values() if isinstance(plugin, SkillProvider)
    ]
    return BotSkillService(db=db, events=events, catalog=tanuki.skills, providers=providers)


async def get_turn_history(db: Database, events: EventSinkDep) -> TurnHistoryProtocol:
    return TurnHistoryService(db=db, catalog=events.store.catalog)


async def get_failed_hooks(db: Database, events: EventSinkDep, tanuki: CurrentTanuki) -> FailedHookService:
    return FailedHookService(db=db, events=events, hooks=tanuki.hooks)


async def get_notices(db: Database, events: EventSinkDep, tanuki: CurrentTanuki) -> NoticeService:
    return NoticeService(db=db, events=events, catalog=tanuki.plugin_registry)


HealthDep = Annotated[HealthService, Depends(get_health_service)]
AccessDep = Annotated[BotAccessProtocol, Depends(get_access)]
FailedHookDep = Annotated[FailedHookService, Depends(get_failed_hooks)]
BotRegistryDep = Annotated[BotRegistryProtocol, Depends(get_bot_registry)]
SkillDep = Annotated[BotSkillProtocol, Depends(get_skills)]
ConnectionDep = Annotated[ConnectionManageProtocol, Depends(get_connections)]
ConnectionResolverDep = Annotated[ConnectionResolverProtocol, Depends(get_connections)]
SubscriptionDep = Annotated[SubscriptionManageProtocol, Depends(get_subscriptions)]
NoticeDep = Annotated[NoticeProtocol, Depends(get_notices)]
NoticeServiceDep = Annotated[NoticeService, Depends(get_notices)]
TurnHistoryDep = Annotated[TurnHistoryProtocol, Depends(get_turn_history)]


async def get_bot_conversation(
    db: Database, events: EventSinkDep, history: TurnHistoryDep
) -> BotConversationProtocol:
    return BotMessageService(db=db, events=events, history=history)


BotConversationDep = Annotated[BotConversationProtocol, Depends(get_bot_conversation)]


async def get_core_tools(
    *,
    db: Database,
    tanuki: CurrentTanuki,
    bots: BotRegistryDep,
    access: AccessDep,
    skills: SkillDep,
    subscriptions: SubscriptionDep,
    connections: ConnectionDep,
) -> list[Tool]:
    return [
        BotBuilderTool(
            db=db,
            registry=bots,
            access=access,
            models=tanuki.models,
            tools=tanuki.plugin_registry.bot_tools,
        ),
        ProfileTool(db=db, registry=bots),
        SkillTool(skills=skills),
        SubscriptionTool(db=db, subscriptions=subscriptions, catalog=tanuki.plugin_registry),
        ConnectionTool(registry=bots, access=access, connections=connections),
    ]


CoreToolsDep = Annotated[list[Tool], Depends(get_core_tools)]


async def get_turn_tools(
    db: Database, tanuki: CurrentTanuki, tools: CoreToolsDep, access: AccessDep
) -> TurnTools:
    return TurnTools(db=db, tools=tools, access=access, plugins=tanuki.plugin_registry)


TurnToolsDep = Annotated[TurnTools, Depends(get_turn_tools)]


async def get_turn_inputs(db: Database, tanuki: CurrentTanuki) -> TurnInputProtocol:
    return TurnInputService(db=db, plugins=tanuki.plugin_registry, hop_limit=tanuki.settings.hop_limit)


TurnInputDep = Annotated[TurnInputProtocol, Depends(get_turn_inputs)]


async def get_turn_steering(
    events: EventSinkDep, history: TurnHistoryDep, inputs: TurnInputDep
) -> TurnSteeringService:
    return TurnSteeringService(events=events, history=history, inputs=inputs)


TurnSteeringDep = Annotated[TurnSteeringService, Depends(get_turn_steering)]


async def get_bot_turn(
    *,
    db: Database,
    tanuki: CurrentTanuki,
    tools: TurnToolsDep,
    connections: ConnectionResolverDep,
    skills: SkillDep,
) -> BotTurnService:
    return BotTurnService(
        tools=tools,
        skill_directories=tanuki.skills.directories,
        db=db,
        models=tanuki.models,
        connections=connections,
        skills=skills,
        turn_timeout=tanuki.settings.turn_timeout,
        request_limit=tanuki.settings.turn_request_limit,
    )


BotTurnDep = Annotated[BotTurnService, Depends(get_bot_turn)]


async def get_optional_user(request: Request, tanuki: CurrentTanuki, identities: IdentityDep) -> User | None:
    for source in tanuki.plugin_registry.identity_sources:
        verified = await source.identify(request=request)

        if verified is not None:
            return await identities.resolve(identity=verified)

    return None


OptionalUser = Annotated[User | None, Depends(get_optional_user)]


async def get_current_user(user: OptionalUser) -> User:
    if user is None:
        raise UnauthenticatedError

    return user


CurrentUser = Annotated[User, Depends(get_current_user)]


async def get_admin_user(user: CurrentUser, identities: IdentityDep) -> User:
    if not identities.is_admin(user=user):
        raise AdminRequiredError

    return user


AdminUser = Annotated[User, Depends(get_admin_user)]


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
