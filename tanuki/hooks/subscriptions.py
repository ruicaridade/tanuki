from typing import override
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.hooks.turns import TurnHooks
from tanuki.lib.hooks import Hook, HookContext, HookSource
from tanuki.proto import SubscriptionCatalogProtocol
from tanuki.schema.events.base import Conversational, Event
from tanuki.services.subscription import SubscriptionMatcher

PREFIX = "subscription:"


class SubscriptionHooks(HookSource):
    def __init__(self, catalog: SubscriptionCatalogProtocol, turns: TurnHooks) -> None:
        self.catalog = catalog
        self.turns = turns

    @override
    async def match(self, db: AsyncSession, event: Event) -> list[Hook]:
        if not isinstance(event, Conversational) or self.catalog.owner(event_type=event.type) is None:
            return []

        matched = await SubscriptionMatcher(db=db).match_event(event=event)
        return [self._hook(subscription_id=subscription.id) for subscription in matched]

    @override
    def resolve(self, name: str) -> Hook | None:
        if not name.startswith(PREFIX):
            return None

        return self._hook(subscription_id=UUID(name.removeprefix(PREFIX)))

    def _hook(self, subscription_id: UUID) -> Hook:
        async def run(event: Event, context: HookContext) -> None:
            await self.turns.request_turn(subscription_id=subscription_id, event=event, context=context)

        def conversation(event: Event) -> str:
            key = event.conversation_key if isinstance(event, Conversational) else event.id
            return f"{PREFIX}{subscription_id}:{key}"

        return Hook(name=f"{PREFIX}{subscription_id}", run=run, partition=conversation)
