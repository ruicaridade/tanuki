from typing import Any, override
from uuid import UUID

from pydantic_core import to_jsonable_python
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.clock import utc_now
from tanuki.lib.engine.queue import MATCHES
from tanuki.models.subscription import Subscription
from tanuki.proto import SubscriptionMatchProtocol
from tanuki.queries import event as events
from tanuki.queries import subscription as subscriptions
from tanuki.schema.events.base import Conversational, Event
from tanuki.schema.events.bot import BotTurnRequested
from tanuki.schema.subscription import SubscriptionCondition, SubscriptionOperator, match_partition

MISSING = object()


class SubscriptionMatcher(SubscriptionMatchProtocol):
    @override
    async def match_event(self, db: AsyncSession, event: Conversational) -> list[Subscription]:
        candidates = await subscriptions.list_active_subscriptions(
            db=db, event_type=event.type, now=utc_now(), subscription_ids=event.subscription_ids
        )
        eligible = [
            subscription
            for subscription in candidates
            if subscription.bot_id != event.author_bot_id
            and all(_holds(condition=condition, event=event) for condition in subscription.filter.conditions)
        ]
        participants = await self._participants(
            db=db,
            bot_ids={subscription.bot_id for subscription in eligible if subscription.filter.in_conversation},
            conversation_key=event.conversation_key,
        )
        matched: dict[UUID, Subscription] = {}
        for subscription in eligible:
            if not subscription.filter.in_conversation or subscription.bot_id in participants:
                matched.setdefault(subscription.bot_id, subscription)

        return list(matched.values())

    async def _participants(self, db: AsyncSession, bot_ids: set[UUID], conversation_key: str) -> set[UUID]:
        if not bot_ids:
            return set()

        partitions = {
            match_partition(bot_id=bot_id, conversation_key=conversation_key): bot_id for bot_id in bot_ids
        }
        pending = await events.list_pending_partitions(db=db, queue=MATCHES, partitions=list(partitions))
        participants = {partitions[key] for key in pending}
        remaining = bot_ids - participants
        if remaining:
            known = await events.list_conversation_bots(
                db=db,
                event_type=BotTurnRequested.type,
                bot_ids=list(remaining),
                conversation_key=conversation_key,
            )
            participants.update(UUID(identifier) for identifier in known)

        return participants


def _holds(condition: SubscriptionCondition, event: Event) -> bool:
    actual = getattr(event, condition.field, MISSING)

    if actual is MISSING:
        return False

    match condition.operator:
        case SubscriptionOperator.EQUALS:
            return _comparable(value=actual) == condition.value
        case SubscriptionOperator.NOT_EQUALS:
            return _comparable(value=actual) != condition.value
        case SubscriptionOperator.CONTAINS:
            return isinstance(actual, (list, tuple, set, frozenset)) and condition.value in [
                _comparable(value=item) for item in actual
            ]


def _comparable(value: Any) -> str | bool | None:
    return value if value is None or isinstance(value, (str, bool)) else str(to_jsonable_python(value))
