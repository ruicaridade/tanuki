from collections.abc import Sequence
from datetime import timedelta
from functools import partial
from typing import override
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.plugin import DEFAULT_ATTEMPTS, EventSource, Handler, HandlerRun, Observer, Plugin, TurnSource
from tanuki.proto.event import EventMatchProtocol
from tanuki.proto.subscription import SubscriptionCatalogProtocol, SubscriptionRunProtocol
from tanuki.schema.events.base import Conversational, Event
from tanuki.schema.invocation import InvocationPlan
from tanuki.schema.subscription import SubscriptionTypeListItem
from tanuki.services.subscription import SubscriptionMatcher

SUBSCRIPTION_PREFIX = "subscription:"


class PluginRegistry(EventMatchProtocol, SubscriptionCatalogProtocol):
    def __init__(self) -> None:
        self.plugins: dict[str, Plugin] = {}
        self.handlers: dict[str, Handler] = {}
        self.event_owners: dict[str, str] = {}
        self.schedules: dict[str, timedelta] = {}
        self.subscription_runner: SubscriptionRunProtocol | None = None

    def register(self, plugin: Plugin) -> None:
        if plugin.name in self.plugins:
            raise PluginRegistrationError(f"a plugin named {plugin.name!r} is already registered")

        self.plugins[plugin.name] = plugin

        for event_type in plugin.events:
            self.event_owners[event_type.type] = plugin.name

        for handler in plugin.handlers():
            self.handlers[handler.name] = handler

        for schedule in plugin.schedules:
            self.schedules[schedule.name] = schedule.every

        if isinstance(plugin, SubscriptionRunProtocol):
            self.subscription_runner = plugin

    def plugin[Kind: Plugin](self, kind: type[Kind]) -> Kind:
        found = next((plugin for plugin in self.plugins.values() if isinstance(plugin, kind)), None)

        if found is None:
            raise PluginRegistrationError(f"no {kind.__name__} is registered")

        return found

    def event_source(self, name: str) -> EventSource | None:
        plugin = self.plugins.get(name)
        return plugin if isinstance(plugin, EventSource) else None

    def turn_source(self, name: str) -> TurnSource | None:
        plugin = self.plugins.get(name)
        return plugin if isinstance(plugin, TurnSource) else None

    def resolve(self, handler: str) -> HandlerRun | None:
        if handler.startswith(SUBSCRIPTION_PREFIX) and self.subscription_runner is not None:
            subscription_id = UUID(handler.removeprefix(SUBSCRIPTION_PREFIX))
            return partial(self.subscription_runner.request_turn, subscription_id)

        found = self.handlers.get(handler)
        return None if found is None else found.run

    @override
    async def match(self, db: AsyncSession, event: Event) -> list[InvocationPlan]:
        plans = [
            InvocationPlan(
                handler=handler.name, keys=handler.plan_keys(event=event), max_attempts=handler.attempts
            )
            for handler in self.handlers.values()
            if handler.matches(event=event)
        ]

        if not isinstance(event, Conversational) or event.type not in self.event_owners:
            return plans

        subscriptions = await SubscriptionMatcher(db=db).match_event(event=event)
        return [
            *plans,
            *(
                InvocationPlan(
                    handler=f"{SUBSCRIPTION_PREFIX}{subscription.id}", keys=[], max_attempts=DEFAULT_ATTEMPTS
                )
                for subscription in subscriptions
            ),
        ]

    @override
    def observer(self, event_type: str) -> Observer | None:
        owner = self.event_owners.get(event_type)
        plugin = None if owner is None else self.plugins.get(owner)
        return plugin if isinstance(plugin, Observer) else None

    @override
    def owner(self, event_type: str) -> str | None:
        return self.event_owners.get(event_type)

    @override
    def subscribable_types(self) -> list[SubscriptionTypeListItem]:
        return [
            SubscriptionTypeListItem(
                event_type=event_type.type,
                plugin=plugin.name,
                fields=_fields(event_type=event_type),
            )
            for plugin in self.plugins.values()
            for event_type in plugin.events
            if issubclass(event_type, Conversational)
        ]


def _fields(event_type: type[Event]) -> list[str]:
    base: Sequence[str] = tuple(Event.model_fields)
    return [name for name in event_type.model_fields if name not in base]
