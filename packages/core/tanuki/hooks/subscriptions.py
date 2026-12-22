from functools import partial
from typing import ClassVar, override
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.dependencies import AccessDep, BotRegistryDep, IdentityDep
from tanuki.lib.engine.hooks import Hook, HookContext, Hooks, HookSource
from tanuki.lib.engine.injection import bind_hook
from tanuki.lib.engine.queue import MATCHES
from tanuki.models.bot import Bot
from tanuki.models.subscription import Subscription
from tanuki.plugin.roles import TurnSource
from tanuki.proto import (
    BotAccessProtocol,
    IdentityProtocol,
    SubscriptionCatalogProtocol,
    SubscriptionMatchProtocol,
)
from tanuki.queries import event as records
from tanuki.queries import subscription as subscriptions
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.events.base import Conversational, Event
from tanuki.schema.events.bot import BotTurnRequested, BotTurnSkipped, TurnSkipReason
from tanuki.schema.subscription import match_partition

PREFIX = "subscription:"


class SubscriptionHooks(Hooks, HookSource):
    name: ClassVar[str] = "subscriptions"

    def __init__(self, catalog: SubscriptionCatalogProtocol, matcher: SubscriptionMatchProtocol) -> None:
        self.catalog = catalog
        self.matcher = matcher

    @override
    async def match(self, db: AsyncSession, event: Event) -> list[Hook]:
        if (
            not isinstance(event, Conversational)
            or not event.starts_turn
            or self.catalog.owner(event_type=event.type) is None
        ):
            return []

        return [
            self._hook(
                subscription_id=subscription.id,
                partition=match_partition(
                    bot_id=subscription.bot_id, conversation_key=event.conversation_key
                ),
            )
            for subscription in await self.matcher.match_event(db=db, event=event)
        ]

    @override
    def resolve(self, name: str) -> Hook | None:
        if not name.startswith(PREFIX):
            return None

        try:
            subscription_id = UUID(name.removeprefix(PREFIX))
        except ValueError:
            return None

        return self._hook(subscription_id=subscription_id, partition=None)

    def _hook(self, subscription_id: UUID, partition: str | None) -> Hook:
        return Hook(
            name=f"{PREFIX}{subscription_id}",
            run=bind_hook(owner=self, method=partial(self.request_turn, subscription_id)),
            partition=None if partition is None else lambda _event: partition,
            queue=MATCHES,
            subscription_id=subscription_id,
        )

    async def request_turn(
        self,
        subscription_id: UUID,
        event: Event,
        context: HookContext,
        *,
        bots: BotRegistryDep,
        identities: IdentityDep,
        access: AccessDep,
    ) -> None:
        subscription = await subscriptions.find_subscription(db=context.db, subscription_id=subscription_id)
        origin_plugin = self.tanuki.plugin_registry.owner(event_type=event.type)

        if subscription is None or origin_plugin is None or not isinstance(event, Conversational):
            return

        if subscription.filter.in_conversation and not await records.exists_bot_turn(
            db=context.db,
            event_type=BotTurnRequested.type,
            bot_id=subscription.bot_id,
            conversation_key=event.conversation_key,
        ):
            return

        bot = await bots.find_bot(bot_id=subscription.bot_id)
        source = self.tanuki.plugin_registry.turn_source(name=origin_plugin)

        if bot is None or source is None:
            return

        initiator_user_id = await _initiator(
            source=source, event=event, context=context, identities=identities
        )

        if not await _may_start(
            bot=bot, subscription=subscription, initiator_user_id=initiator_user_id, access=access
        ):
            await context.events.emit(
                event=BotTurnSkipped(
                    key=f"{BotTurnSkipped.type}:{TurnSkipReason.ACCESS_DENIED}:{event.id}:{bot.id}",
                    bot_id=bot.id,
                    origin_event_id=event.id,
                    origin_plugin=origin_plugin,
                    conversation_key=event.conversation_key,
                    delivery=subscription.delivery,
                    initiator_user_id=initiator_user_id,
                    reason=TurnSkipReason.ACCESS_DENIED,
                    subscription_id=subscription.id,
                    owner_emails=await access.owner_emails(bot=bot),
                )
            )
            return

        await context.events.emit(
            event=BotTurnRequested(
                bot_id=bot.id,
                origin_event_id=event.id,
                origin_plugin=origin_plugin,
                background=event.background,
                isolated=event.isolated,
                conversation_key=event.conversation_key,
                delivery=subscription.delivery,
                initiator_user_id=initiator_user_id,
                subscription_id=subscription.id,
                actor_id=event.actor_id,
                memory_actor_id=event.memory_actor_id,
                instruction=subscription.instruction,
            )
        )


async def _initiator(
    source: TurnSource, event: Conversational, context: HookContext, identities: IdentityProtocol
) -> UUID | None:
    found = await source.initiator(db=context.db, event=event)

    if found is None:
        return None

    if found.identity is None:
        return found.user_id

    linked = await identities.resolve(identity=found.identity)
    return linked.id


async def _may_start(
    bot: Bot, subscription: Subscription, initiator_user_id: UUID | None, access: BotAccessProtocol
) -> bool:
    if await access.allows(bot=bot, user_id=initiator_user_id, level=BotAccessLevel.USE):
        return True

    return subscription.created_by_user_id is not None and await access.allows(
        bot=bot, user_id=subscription.created_by_user_id, level=BotAccessLevel.EDIT
    )
