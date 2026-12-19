from collections.abc import AsyncGenerator, Mapping, Sequence
from contextlib import AsyncExitStack, asynccontextmanager
from typing import override

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.lib.plugin import (
    AnyIntegration,
    EventSource,
    HarnessPlugin,
    IdentitySource,
    IntegrationPlugin,
    ModelPlugin,
    Observer,
    Plugin,
    PluginTurn,
    SandboxPlugin,
    TurnSource,
    WorkflowAction,
)
from tanuki.proto import SubscriptionCatalogProtocol, TurnPluginsProtocol
from tanuki.schema.connection import UnsealedConnection
from tanuki.schema.events.base import Conversational, Event
from tanuki.schema.events.catalog import EventCatalog
from tanuki.schema.subscription import SubscriptionTypeListItem
from tanuki.tools.base import ToolContext


class PluginRegistry(SubscriptionCatalogProtocol, TurnPluginsProtocol):
    def __init__(self) -> None:
        self.events = EventCatalog()
        self.plugins: dict[str, Plugin] = {}
        self.event_owners: dict[str, str] = {}
        self.sandbox: SandboxPlugin | None = None
        self.model_plugins: list[ModelPlugin | HarnessPlugin] = []
        self.harnesses: dict[str, HarnessPlugin] = {}
        self.identity_sources: list[IdentitySource] = []
        self.integrations: dict[str, AnyIntegration] = {}
        self.bot_tools: dict[str, str] = {}

    def _validate(self, plugin: Plugin) -> None:
        if plugin.name in self.plugins:
            raise PluginRegistrationError(f"a plugin named {plugin.name!r} is already registered")

        if isinstance(plugin, SandboxPlugin) and self.sandbox is not None:
            raise PluginRegistrationError(
                f"plugin {plugin.name!r} provides a sandbox, but {self.sandbox.name!r} already does"
            )

        if isinstance(plugin, ModelPlugin):
            harness = getattr(plugin, "harness", None)
            if not isinstance(harness, type) or not issubclass(harness, HarnessPlugin):
                raise PluginRegistrationError(f"model provider {plugin.name!r} must declare a HarnessPlugin")

        receipts = (
            plugin.delivery_receipt if isinstance(plugin, WorkflowAction) else None,
            plugin.reply_receipt if isinstance(plugin, Observer) else None,
        )
        if any(receipt is not None and receipt not in plugin.events for receipt in receipts):
            raise PluginRegistrationError(f"plugin {plugin.name!r} must register its workflow receipts")

        for directory in plugin.skill_directories:
            if directory.scope != "all" and not (
                directory.scope == "connected" and isinstance(plugin, IntegrationPlugin)
            ):
                raise PluginRegistrationError(f"invalid skill scope {directory.scope!r} for {plugin.name!r}")

        for tool_name in plugin.bot_tools:
            if tool_name in self.bot_tools:
                raise PluginRegistrationError(f"two plugins offer a bot tool named {tool_name!r}")

    def register(self, plugin: Plugin) -> None:
        self._validate(plugin=plugin)
        self.events.register(events=plugin.events)

        self.plugins[plugin.name] = plugin
        self.bot_tools.update(plugin.bot_tools)

        self.event_owners.update({event.type: plugin.name for event in plugin.events})

        if isinstance(plugin, SandboxPlugin):
            self.sandbox = plugin

        if isinstance(plugin, HarnessPlugin):
            self.harnesses[plugin.name] = plugin

        if isinstance(plugin, (ModelPlugin, HarnessPlugin)):
            self.model_plugins.append(plugin)

        if isinstance(plugin, IdentitySource):
            self.identity_sources.append(plugin)

        if isinstance(plugin, IntegrationPlugin):
            self.integrations[plugin.name] = plugin

    @asynccontextmanager
    @override
    async def open_turn(
        self, db: AsyncSession, context: ToolContext, connected: Mapping[str, UnsealedConnection]
    ) -> AsyncGenerator[tuple[list[Plugin], list[PluginTurn]]]:
        async with AsyncExitStack() as stack:
            active = [
                plugin
                for plugin in self.plugins.values()
                if not isinstance(plugin, IntegrationPlugin) or plugin.name in connected
            ]
            turns = [
                await stack.enter_async_context(
                    plugin.connect(db=db, context=context, connection=connected[plugin.name])
                    if isinstance(plugin, IntegrationPlugin)
                    else plugin.turn(db=db, context=context)
                )
                for plugin in active
            ]
            for plugin, turn in zip(active, turns, strict=True):
                turn.skills.extend(
                    directory.path for directory in plugin.skill_directories if directory.scope == "connected"
                )
            yield active, turns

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
            if isinstance(plugin, Observer)
            for event_type in plugin.events
            if issubclass(event_type, Conversational)
        ]


def _fields(event_type: type[Event]) -> list[str]:
    base: Sequence[str] = tuple(Conversational.model_fields)
    return [name for name in event_type.model_fields if name not in base]
