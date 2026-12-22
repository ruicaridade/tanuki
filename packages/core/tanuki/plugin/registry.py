from collections.abc import AsyncGenerator, Mapping, Sequence
from contextlib import AsyncExitStack, asynccontextmanager
from typing import override

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.plugin import PluginRegistrationError
from tanuki.plugin.base import Plugin
from tanuki.plugin.ingress import EventSource
from tanuki.plugin.integration import AnyIntegration, IntegrationPlugin
from tanuki.plugin.replies import ReplyChannel
from tanuki.plugin.roles import IdentitySource, Observer, SandboxPlugin, TurnSource
from tanuki.plugin.runtime import RuntimePlugin
from tanuki.plugin.turn import PluginTurn
from tanuki.plugin.workflow import WorkflowAction
from tanuki.proto import SubscriptionCatalogProtocol, TurnPluginsProtocol
from tanuki.schema.connection import UnsealedConnection
from tanuki.schema.events.base import Conversational, Event
from tanuki.schema.events.catalog import EventCatalog
from tanuki.schema.permission import ToolPermission
from tanuki.schema.subscription import SubscriptionTypeListItem
from tanuki.schema.workflow import TimedTrigger
from tanuki.tools.base import ToolContext


class PluginRegistry(SubscriptionCatalogProtocol, TurnPluginsProtocol):
    def __init__(self) -> None:
        self.permissions: dict[str, tuple[str, ToolPermission]] = {}
        self.events = EventCatalog()
        self.plugins: dict[str, Plugin] = {}
        self.event_owners: dict[str, str] = {}
        self.sandbox: SandboxPlugin | None = None
        self.handled: dict[type[Event], str] = {}
        self.runtimes: list[RuntimePlugin] = []
        self.identity_sources: list[IdentitySource] = []
        self.integrations: dict[str, AnyIntegration] = {}
        self.bot_tools: dict[str, str] = {}

    def _validate(self, plugin: Plugin) -> None:
        if plugin.name in self.plugins:
            raise PluginRegistrationError(f"a plugin named {plugin.name!r} is already registered")

        if isinstance(plugin, RuntimePlugin):
            tokens = [token for runtime in (*self.runtimes, plugin) for token in runtime.worker_tokens]
            if len(set(tokens)) != len(tokens):
                raise PluginRegistrationError("Each worker pool needs its own credential")

        if isinstance(plugin, SandboxPlugin) and self.sandbox is not None:
            raise PluginRegistrationError(
                f"plugin {plugin.name!r} provides a sandbox, but {self.sandbox.name!r} already does"
            )

        self._validate_requests(plugin=plugin)

        if plugin.tables is not None and any(
            not table.startswith(f"{plugin.name}_") for table in plugin.tables.metadata.tables
        ):
            raise PluginRegistrationError(f"tables of plugin {plugin.name!r} must start with its name")

        names = [permission.name for permission in plugin.permissions]
        if len(set(names)) != len(names) or self.permissions.keys() & set(names):
            raise PluginRegistrationError(f"Duplicate tool permission for {plugin.name!r}")

        receipts = (
            plugin.delivery_receipt if isinstance(plugin, WorkflowAction) else None,
            plugin.reply_receipt if isinstance(plugin, ReplyChannel) else None,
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

    def _validate_requests(self, plugin: Plugin) -> None:
        for request in plugin.handles:
            if request in self.handled:
                raise PluginRegistrationError(
                    f"plugin {self.handled[request]!r} already handles {request.type!r}"
                )

        hooked = {declaration.trigger.event_type for declaration in plugin.declarations()}
        if not hooked.issuperset(plugin.handles):
            raise PluginRegistrationError(f"plugin {plugin.name!r} needs a hook for each request it handles")

    def register(self, plugin: Plugin) -> None:
        self._validate(plugin=plugin)
        self.events.register(events=plugin.events)

        self.plugins[plugin.name] = plugin
        self.permissions.update({item.name: (plugin.name, item) for item in plugin.permissions})
        self.bot_tools.update(plugin.bot_tools)

        self.event_owners.update({event.type: plugin.name for event in plugin.events})
        self.handled.update(dict.fromkeys(plugin.handles, plugin.name))

        if isinstance(plugin, SandboxPlugin):
            self.sandbox = plugin

        if isinstance(plugin, RuntimePlugin):
            self.runtimes.append(plugin)

        if isinstance(plugin, IdentitySource):
            self.identity_sources.append(plugin)

        if isinstance(plugin, IntegrationPlugin):
            self.integrations[plugin.name] = plugin

    @asynccontextmanager
    @override
    async def open_turn(
        self, db: AsyncSession, context: ToolContext, connected: Mapping[str, UnsealedConnection]
    ) -> AsyncGenerator[list[tuple[Plugin, PluginTurn]]]:
        async with AsyncExitStack() as stack:
            opened: list[tuple[Plugin, PluginTurn]] = []

            for plugin in self.plugins.values():
                if not isinstance(plugin, IntegrationPlugin):
                    entered = plugin.turn(db=db, context=context)
                elif plugin.name in connected:
                    entered = plugin.connect(db=db, context=context, connection=connected[plugin.name])
                else:
                    continue

                turn = await stack.enter_async_context(entered)
                turn.skills.extend(
                    directory.path for directory in plugin.skill_directories if directory.scope == "connected"
                )
                opened.append((plugin, turn))

            yield opened

    def event_source(self, name: str) -> EventSource | None:
        plugin = self.plugins.get(name)
        return plugin if isinstance(plugin, EventSource) else None

    def turn_source(self, name: str) -> TurnSource | None:
        plugin = self.plugins.get(name)
        return plugin if isinstance(plugin, TurnSource) else None

    @property
    def timed_trigger(self) -> type[TimedTrigger] | None:
        return next((kind for kind in self.events.types.values() if issubclass(kind, TimedTrigger)), None)

    @property
    def internal_types(self) -> frozenset[str]:
        return frozenset(
            event.type
            for plugin in self.plugins.values()
            if isinstance(plugin, TurnSource) and plugin.internal
            for event in plugin.events
            if issubclass(event, Conversational)
        )

    def is_internal(self, source: str | None) -> bool:
        plugin = None if source is None else self.turn_source(name=source)
        return plugin is not None and plugin.internal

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
