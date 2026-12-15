import json
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.clock import utc_now
from tanuki.lib.registry import PluginRegistry
from tanuki.models.subscription import Subscription
from tanuki.plugins.dashboard import queries
from tanuki.plugins.dashboard.events import (
    ActionRequested,
    NotificationDelivered,
    StepBlocked,
    StepCompleted,
    StepReady,
    ThreadCreated,
    ThreadUpdated,
    WorkflowSaved,
)
from tanuki.plugins.dashboard.schema import TriggerOption
from tanuki.queries.subscription import list_active_subscriptions
from tanuki.schema.events.api import ApiMessageReceived
from tanuki.schema.events.base import Conversational, Event
from tanuki.schema.events.bot import (
    BotDeleted,
    BotSubscriptionCreated,
    BotSubscriptionDeleted,
    BotTurnEvent,
    TurnDelivery,
)
from tanuki.schema.events.tanuki import ScheduleFired
from tanuki.schema.subscription import SubscriptionCondition, SubscriptionCreate, SubscriptionOperator
from tanuki.schema.workflow import WorkflowWriteRequested

PRIVATE = (ApiMessageReceived, ThreadCreated, ThreadUpdated, NotificationDelivered)
INTERNAL = (
    WorkflowWriteRequested,
    Conversational,
    ScheduleFired,
    ActionRequested,
    StepCompleted,
    StepBlocked,
)


def bot_scoped(kind: type[Event]) -> bool:
    field = kind.model_fields.get("bot_id")
    return field is not None and field.annotation is UUID


def requires_admin(kind: type[Event]) -> bool:
    return kind is BotDeleted or not bot_scoped(kind=kind)


def _paths(kind: type[Event]) -> dict[str, str]:
    fields = {"bot_id": "bot_id"} if bot_scoped(kind=kind) else {}
    return fields | {path.replace(".", "_"): path for path in kind.trigger_fields}


def option(registry: PluginRegistry, kind: type[Event], admin: bool) -> TriggerOption | None:
    if issubclass(kind, INTERNAL) or (not admin and requires_admin(kind=kind)):
        return None
    return TriggerOption(
        event_type=kind.type,
        plugin=registry.owner(event_type=kind.type) or kind.type.partition(".")[0],
        fields=list(_paths(kind=kind)),
        boolean_fields=tuple(
            field
            for field in kind.trigger_fields
            if field in kind.model_fields and kind.model_fields[field].annotation is bool
        ),
        scope="personal"
        if issubclass(kind, PRIVATE)
        else "workspace"
        if requires_admin(kind=kind)
        else "bot",
        reply=False,
        requires_connection=False,
    )


def valid(option: TriggerOption, draft: SubscriptionCreate, bots: set[UUID]) -> bool:
    if draft.delivery != TurnDelivery.NONE or draft.filter.in_conversation:
        return False
    identifiers = {str(bot) for bot in bots}
    for condition in draft.filter.conditions:
        field, value = condition.field, condition.value
        if field not in option.fields:
            return False
        if field in option.boolean_fields:
            if not isinstance(value, bool) or condition.operator == SubscriptionOperator.CONTAINS:
                return False
            continue
        if not isinstance(value, str) or not value.strip():
            return False
        if field == "bot_id" and (
            value not in identifiers or condition.operator == SubscriptionOperator.CONTAINS
        ):
            return False
    return True


def _value(event: Event, path: str) -> str | bool | None:
    if path == "origin_plugin" and isinstance(event, BotTurnEvent) and event.origin_plugin is None:
        return "api"
    value: object = event
    for part in path.split("."):
        value = getattr(value, part, None)
    if isinstance(value, bool):
        return value
    return str(value) if isinstance(value, (str, UUID, int)) else None


def _matches(condition: SubscriptionCondition, value: str | bool | None) -> bool:
    match condition.operator:
        case SubscriptionOperator.EQUALS:
            return value == condition.value
        case SubscriptionOperator.NOT_EQUALS:
            return value != condition.value
        case SubscriptionOperator.CONTAINS:
            return isinstance(value, str) and isinstance(condition.value, str) and condition.value in value


def details(event: Event) -> str:
    fields = {field: _value(event=event, path=path) for field, path in _paths(kind=type(event)).items()}
    return json.dumps(
        {"event": event.type, "time": event.occurred_at.isoformat(), **fields}, ensure_ascii=False
    )


def matches(event: Event, subscription: Subscription) -> bool:
    if event.type != subscription.event_type or subscription.created_by_user_id is None:
        return False
    if isinstance(event, PRIVATE) and event.user_id != subscription.created_by_user_id:
        return False
    if (
        isinstance(event, (WorkflowSaved, BotSubscriptionCreated))
        and event.subscription_id == subscription.id
    ):
        return False
    paths = _paths(kind=type(event))
    return all(
        condition.field in paths
        and _matches(condition=condition, value=_value(event=event, path=paths[condition.field]))
        for condition in subscription.filter.conditions
    )


async def candidates(db: AsyncSession, event: Event) -> list[UUID]:
    if isinstance(event, INTERNAL):
        return []
    if isinstance(event, BotTurnEvent) and event.origin_plugin == "dashboard":
        return []
    if (
        isinstance(event, (BotSubscriptionCreated, BotSubscriptionDeleted))
        and event.event_type == StepReady.type
    ):
        return []

    active = await list_active_subscriptions(db=db, event_type=event.type, now=utc_now())
    matched = [item.id for item in active if matches(event=event, subscription=item)]
    if not matched or not event.correlation_id:
        return matched
    started = await queries.list_started_workflows(db=db, correlation_id=event.chain_id)
    return [identifier for identifier in matched if str(identifier) not in started]
