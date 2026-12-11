from collections.abc import AsyncIterator
from typing import Annotated

from fastapi import Depends, Request
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.identity import AdminRequiredError, UnauthenticatedError
from tanuki.lib.events import EventSink
from tanuki.lib.providers import ServiceScope
from tanuki.lib.state import CurrentRuntime
from tanuki.models.bot import Bot
from tanuki.models.user import User
from tanuki.proto import (
    BotAccessProtocol,
    BotConversationProtocol,
    BotRegistryProtocol,
    BotSkillProtocol,
    ConnectionManageProtocol,
    HealthProtocol,
    IdentityProtocol,
    ReactionRecoveryProtocol,
    SubscriptionManageProtocol,
)
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.bot import BotName


async def get_session(runtime: CurrentRuntime) -> AsyncIterator[AsyncSession]:
    async with runtime.session_factory() as session:
        yield session


Database = Annotated[AsyncSession, Depends(get_session)]


async def get_event_sink(db: Database, runtime: CurrentRuntime) -> EventSink:
    return EventSink(db=db, store=runtime.event_store)


EventSinkDep = Annotated[EventSink, Depends(get_event_sink)]


async def get_services(runtime: CurrentRuntime, events: EventSinkDep) -> ServiceScope:
    return runtime.services(events=events)


ServicesDep = Annotated[ServiceScope, Depends(get_services)]


async def get_health_service(services: ServicesDep) -> HealthProtocol:
    return services.health


async def get_identities(services: ServicesDep) -> IdentityProtocol:
    return services.identities


async def get_access(services: ServicesDep) -> BotAccessProtocol:
    return services.access


HealthDep = Annotated[HealthProtocol, Depends(get_health_service)]
IdentityDep = Annotated[IdentityProtocol, Depends(get_identities)]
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


async def get_bot_registry(services: ServicesDep) -> BotRegistryProtocol:
    return services.bots


async def get_subscriptions(services: ServicesDep) -> SubscriptionManageProtocol:
    return services.subscriptions


async def get_bot_conversation(services: ServicesDep) -> BotConversationProtocol:
    return services.messages


async def get_connections(services: ServicesDep) -> ConnectionManageProtocol:
    return services.connections


async def get_skills(services: ServicesDep) -> BotSkillProtocol:
    return services.skills


async def get_reactions(services: ServicesDep) -> ReactionRecoveryProtocol:
    return services.reactions


ReactionDep = Annotated[ReactionRecoveryProtocol, Depends(get_reactions)]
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
