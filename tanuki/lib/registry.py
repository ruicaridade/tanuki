from collections.abc import Sequence
from typing import override

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.plugin import EventSource, Observer, Plugin, TurnSource
from tanuki.proto import SubscriptionCatalogProtocol
from tanuki.schema.events.base import Conversational, Event
from tanuki.schema.subscription import SubscriptionTypeListItem


class PluginRegistry(SubscriptionCatalogProtocol):
    def __init__(self) -> None:
        self.plugins: dict[str, Plugin] = {}
        self.event_owners: dict[str, str] = {}

    def register(self, plugin: Plugin) -> None:
        if plugin.name in self.plugins:
            raise PluginRegistrationError(f"a plugin named {plugin.name!r} is already registered")

        self.plugins[plugin.name] = plugin

        for event_type in plugin.events:
            self.event_owners[event_type.type] = plugin.name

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
