import json
from typing import get_args
from uuid import UUID

from pydantic import BaseModel
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.clock import utc_now
from tanuki.lib.registry import PluginRegistry
from tanuki.models.subscription import Subscription
from tanuki.plugins.automation.schedules.events import ScheduleCheckRequested, TimerReviewRequested
from tanuki.plugins.automation.workflows import queries
from tanuki.plugins.automation.workflows.events import (
    ActionRequested,
    AuditCompleted,
    AuditRequested,
    ExpectationsRequested,
    NotificationDelivered,
    OutageCheckRequested,
    ProbeRequested,
    RecoveryEvent,
    RepairRequested,
    ReviewExpired,
    RunCheckRequested,
    RunInspected,
    ScenarioRequested,
    StepBlocked,
    StepCompleted,
    StepReady,
    StepSkipped,
    WorkflowSaved,
)
from tanuki.plugins.automation.workflows.schema import TriggerOption
from tanuki.plugins.automation.workflows.source import WorkflowSource
from tanuki.queries.subscription import list_active_subscriptions
from tanuki.schema.events.base import Conversational, Event, PersonalEvent
from tanuki.schema.events.bot import (
    BotDeleted,
    BotSubscriptionCreated,
    BotSubscriptionDeleted,
    BotTurnEvent,
    TurnDelivery,
)
from tanuki.schema.events.tanuki import ScheduleFired
from tanuki.schema.subscription import (
    SubscriptionCondition,
    SubscriptionCreate,
    SubscriptionFilter,
    SubscriptionOperator,
)
from tanuki.schema.workflow import WorkflowSignal, WorkflowWriteRequested

INTERNAL = (
    RunInspected,
    AuditCompleted,
    RecoveryEvent,
    OutageCheckRequested,
    ReviewExpired,
    WorkflowWriteRequested,
    Conversational,
    ScheduleFired,
    ScheduleCheckRequested,
    TimerReviewRequested,
    RunCheckRequested,
    ActionRequested,
    StepCompleted,
    StepSkipped,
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


def field_type(kind: type[Event], name: str) -> str:
    path = _paths(kind=kind).get(name, name)
    annotation: object = kind
    nullable = False
    for part in path.split("."):
        if not isinstance(annotation, type) or not issubclass(annotation, BaseModel):
            return "unknown"
        field = annotation.model_fields.get(part)
        if not field:
            return "unknown"
        annotation = field.annotation
        members = get_args(annotation)
        if type(None) in members:
            nullable = True
            annotation = next((member for member in members if member is not type(None)), None)
    if annotation is bool:
        result = "boolean"
    elif annotation is int:
        result = "integer"
    elif annotation in (str, UUID) or (isinstance(annotation, type) and issubclass(annotation, str)):
        result = "string"
    else:
        return "unknown"
    return result + ("?" if nullable else "")


def option(registry: PluginRegistry, kind: type[Event], admin: bool) -> TriggerOption | None:
    if issubclass(kind, INTERNAL) or (not admin and requires_admin(kind=kind)):
        return None
    bound = issubclass(kind, WorkflowSignal)
    observer = registry.observer(event_type=kind.type)
    if bound and (not observer or not observer.offers_signal(event_type=kind.type)):
        return None
    return TriggerOption(
        event_type=kind.type,
        plugin=registry.owner(event_type=kind.type) or kind.type.partition(".")[0],
        fields=list(_paths(kind=kind)),
        boolean_fields=tuple(
            field for field in _paths(kind=kind) if field_type(kind=kind, name=field).startswith("boolean")
        ),
        scope="personal"
        if issubclass(kind, PersonalEvent)
        else "workspace"
        if requires_admin(kind=kind)
        else "bot",
        reply=False,
        requires_connection=bound,
        external_delivery=bound and observer is not None and observer.supports_external_delivery,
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


def _value(event: Event, path: str) -> str | bool | int | None:
    if path == "origin_plugin" and isinstance(event, BotTurnEvent) and event.origin_plugin is None:
        return "api"
    value: object = event
    for part in path.split("."):
        value = getattr(value, part, None)
    if isinstance(value, (str, int)):
        return value
    return str(value) if isinstance(value, UUID) else None


def _matches(condition: SubscriptionCondition, value: str | bool | int | None) -> bool:
    if type(value) is int:
        value = str(value)
    match condition.operator:
        case SubscriptionOperator.EQUALS:
            return value == condition.value
        case SubscriptionOperator.NOT_EQUALS:
            return value != condition.value
        case SubscriptionOperator.CONTAINS:
            return isinstance(value, str) and isinstance(condition.value, str) and condition.value in value


def accepts(event_filter: SubscriptionFilter, fields: dict[str, str | int | bool | None]) -> bool:
    return all(
        condition.field in fields and _matches(condition=condition, value=fields[condition.field])
        for condition in event_filter.conditions
    )


def values(event: Event) -> dict[str, str | int | bool | None]:
    return {field: _value(event=event, path=path) for field, path in _paths(kind=type(event)).items()}


def details(event: Event) -> str:
    fields = values(event=event)
    return json.dumps(
        {"event": event.type, "time": event.occurred_at.isoformat(), **fields}, ensure_ascii=False
    )


def matches(event: Event, subscription: Subscription) -> bool:
    if event.type != subscription.event_type or subscription.created_by_user_id is None:
        return False
    if isinstance(event, WorkflowSignal) and event.bot_id != subscription.bot_id:
        return False
    if isinstance(event, PersonalEvent) and event.user_id != subscription.created_by_user_id:
        return False
    if (
        isinstance(event, (WorkflowSaved, BotSubscriptionCreated))
        and event.subscription_id == subscription.id
    ):
        return False
    return accepts(event_filter=subscription.filter, fields=values(event=event))


async def candidates(db: AsyncSession, event: Event) -> list[UUID]:
    if isinstance(event, Conversational) and event.workflow_only:
        return list(event.subscription_ids or ())
    if isinstance(event, INTERNAL) or (isinstance(event, NotificationDelivered) and event.watchdog):
        return []
    if isinstance(event, BotTurnEvent) and WorkflowSource.owns_turn(origin=event.origin_plugin):
        return []
    if isinstance(event, (BotSubscriptionCreated, BotSubscriptionDeleted)) and event.event_type in (
        StepReady.type,
        RepairRequested.type,
        AuditRequested.type,
        ProbeRequested.type,
        ExpectationsRequested.type,
        ScenarioRequested.type,
    ):
        return []

    active = await list_active_subscriptions(db=db, event_type=event.type, now=utc_now())
    matched = [item.id for item in active if matches(event=event, subscription=item)]
    if not matched or not event.correlation_id:
        return matched
    started = await queries.list_started_workflows(db=db, correlation_id=event.chain_id)
    return [identifier for identifier in matched if str(identifier) not in started]
