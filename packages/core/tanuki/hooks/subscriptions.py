from functools import partial
from typing import override
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.hooks.turns import TurnHooks
from tanuki.lib.hooks import Hook, HookSource
from tanuki.lib.injection import bind_hook
from tanuki.lib.queue import MATCHES, match_partition
from tanuki.proto import SubscriptionCatalogProtocol, SubscriptionMatchProtocol
from tanuki.schema.events.base import Conversational, Event

PREFIX = "subscription:"


class SubscriptionHooks(HookSource):
    def __init__(
        self, catalog: SubscriptionCatalogProtocol, turns: TurnHooks, matcher: SubscriptionMatchProtocol
    ) -> None:
        self.catalog = catalog
        self.turns = turns
        self.matcher = matcher

    @override
    async def match(self, db: AsyncSession, event: Event) -> list[Hook]:
        if (
            not isinstance(event, Conversational)
            or event.workflow_only
            or self.catalog.owner(event_type=event.type) is None
        ):
            return []

        matched = await self.matcher.match_event(db=db, event=event)
        return [
            self._hook(
                subscription_id=subscription.id,
                partition=match_partition(
                    bot_id=subscription.bot_id, conversation_key=event.conversation_key
                ),
            )
            for subscription in matched
        ]

    @override
    def resolve(self, name: str) -> Hook | None:
        if not name.startswith(PREFIX):
            return None

        try:
            identifier = UUID(name.removeprefix(PREFIX))
        except ValueError:
            return None

        return self._hook(subscription_id=identifier, partition=None)

    def _hook(self, subscription_id: UUID, partition: str | None) -> Hook:
        return Hook(
            name=f"{PREFIX}{subscription_id}",
            run=bind_hook(owner=self.turns, method=partial(self.turns.request_turn, subscription_id)),
            partition=None if partition is None else lambda _event: partition,
            queue=MATCHES,
        )
