import inspect
from abc import ABC, abstractmethod
from collections.abc import Awaitable, Callable, Mapping, Sequence
from contextlib import AbstractAsyncContextManager
from dataclasses import dataclass
from typing import TYPE_CHECKING, Any, ClassVar, override
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.hook import HookDefinitionError, HookRegistrationError
from tanuki.lib.events import EventSink, EventStore
from tanuki.lib.injection import bind_hook, inject
from tanuki.lib.queue import REACTIONS, SERIAL
from tanuki.proto import EventMatchProtocol
from tanuki.schema.events.base import Event
from tanuki.schema.events.tanuki import HookFailed
from tanuki.schema.reaction import Reaction

if TYPE_CHECKING:
    from tanuki.lib.checkpoints import TurnJournal
    from tanuki.lib.context import PluginContext, TanukiContext

MAX_HOOK_NAME = 200

type Predicate = Callable[[Event], bool]
type Partition = Callable[[Event], str]
type HookMethod = Callable[..., Awaitable[None]]
type HookRun = Callable[[Event, HookContext], Awaitable[None]]


@dataclass(frozen=True)
class Schedule:
    name: str
    cron: str
    timezone: str | None = None


@dataclass(frozen=True)
class HookContext:
    db: AsyncSession
    event: Event
    final_attempt: bool
    store: EventStore
    events: EventSink
    journal: TurnJournal | None = None
    operation_id: UUID | None = None


@dataclass(frozen=True)
class HookSpec:
    name: str
    event_type: type[Event]
    when: Predicate | None
    partition: Partition | None
    external_write: bool


@dataclass(frozen=True)
class Hook:
    name: str
    run: HookRun
    partition: Partition | None = None
    queue: str | None = None
    external_write: bool = False

    def reaction(self, event: Event) -> Reaction:
        if self.partition is None:
            return Reaction(hook=self.name, queue=self.queue or REACTIONS, partition=None)

        return Reaction(hook=self.name, queue=self.queue or SERIAL, partition=self.partition(event))


@dataclass(frozen=True)
class Trigger:
    event_type: type[Event]
    when: Predicate | None

    def matches(self, event: Event) -> bool:
        return isinstance(event, self.event_type) and (self.when is None or self.when(event))


@dataclass(frozen=True)
class Binding:
    trigger: Trigger
    hook: Hook


SPECS: dict[HookMethod, HookSpec] = {}


def hook[Method: HookMethod, Matched: Event](
    event_type: type[Matched],
    *,
    name: str,
    external_write: bool = False,
    when: Callable[[Matched], bool] | None = None,
    partition: Callable[[Matched], str] | None = None,
) -> Callable[[Method], Method]:
    def matches(event: Event) -> bool:
        return isinstance(event, event_type) and (when is None or when(event))

    def partition_of(event: Event) -> str:
        if partition is None or not isinstance(event, event_type):
            raise HookDefinitionError(f"{event.type} can't be partitioned as {event_type.type}")

        return partition(event)

    def declare(method: Method) -> Method:
        if not name or method in SPECS:
            raise HookDefinitionError("a method needs one named hook")

        SPECS[method] = HookSpec(
            name=name,
            event_type=event_type,
            external_write=external_write,
            when=matches if when is not None else None,
            partition=partition_of if partition is not None else None,
        )
        return method

    return declare


class Hooks(ABC):
    schedules: ClassVar[tuple[Schedule, ...]] = ()
    bound: TanukiContext | None = None

    @property
    @abstractmethod
    def name(self) -> str: ...

    @property
    def started(self) -> TanukiContext:
        if self.bound is None:
            raise HookRegistrationError(f"{self.name!r} hasn't started")

        return self.bound

    @property
    def tanuki(self) -> PluginContext:
        return self.started

    def bind(self, tanuki: TanukiContext) -> None:
        self.bound = tanuki

    def inject[Value](
        self,
        provider: Callable[..., Awaitable[Value]],
        events: EventSink,
        overrides: Mapping[Callable[..., Any], Callable[..., Any]] | None = None,
    ) -> AbstractAsyncContextManager[Value]:
        return inject(provider=provider, tanuki=self.started, events=events, overrides=overrides)

    def bindings(self) -> list[Binding]:
        found: list[Binding] = []

        for method_name, method in inspect.getmembers(type(self), inspect.iscoroutinefunction):
            spec = SPECS.get(method)

            if spec is None:
                continue

            found.append(
                Binding(
                    trigger=Trigger(event_type=spec.event_type, when=spec.when),
                    hook=Hook(
                        name=f"{self.name}.{spec.name}",
                        run=bind_hook(owner=self, method=getattr(self, method_name)),
                        partition=spec.partition,
                        external_write=spec.external_write,
                    ),
                ),
            )

        return found


class HookSource(ABC):
    @abstractmethod
    async def match(self, db: AsyncSession, event: Event) -> list[Hook]: ...

    @abstractmethod
    def resolve(self, name: str) -> Hook | None: ...


class DeclaredHooks(HookSource):
    def __init__(self) -> None:
        self.owners: set[str] = set()
        self.bindings: dict[str, Binding] = {}
        self.schedules: list[Schedule] = []

    def add(self, hooks: Hooks) -> None:
        if hooks.name in self.owners:
            raise HookRegistrationError(f"hooks named {hooks.name!r} are already registered")

        bindings = hooks.bindings()
        names = [binding.hook.name for binding in bindings]
        schedules = [schedule.name for schedule in (*self.schedules, *hooks.schedules)]

        if any(len(name) > MAX_HOOK_NAME or name.startswith("subscription:") for name in names):
            raise HookRegistrationError(f"invalid hook name in {hooks.name!r}")

        if len(set(names)) != len(names) or self.bindings.keys() & set(names):
            raise HookRegistrationError(f"duplicate hook in {hooks.name!r}")

        if len(set(schedules)) != len(schedules):
            raise HookRegistrationError(f"duplicate schedule in {hooks.name!r}")

        self.owners.add(hooks.name)
        self.schedules.extend(hooks.schedules)

        for binding in bindings:
            self.bindings[binding.hook.name] = binding

    @override
    async def match(self, db: AsyncSession, event: Event) -> list[Hook]:
        return [binding.hook for binding in self.bindings.values() if binding.trigger.matches(event=event)]

    @override
    def resolve(self, name: str) -> Hook | None:
        binding = self.bindings.get(name)
        return None if binding is None else binding.hook


class HookRegistry(EventMatchProtocol):
    def __init__(self, sources: Sequence[HookSource]) -> None:
        self.sources = list(sources)

    @override
    async def match(self, db: AsyncSession, event: Event) -> list[Reaction]:
        return [
            matched.reaction(event=event)
            for source in self.sources
            for matched in await source.match(db=db, event=event)
            if not isinstance(event, HookFailed) or matched.name != event.hook
        ]

    def resolve(self, name: str) -> Hook | None:
        return next(
            (found for source in self.sources if (found := source.resolve(name=name)) is not None), None
        )
