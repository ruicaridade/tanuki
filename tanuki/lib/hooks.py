import inspect
from abc import ABC, abstractmethod
from collections.abc import Awaitable, Callable, Sequence
from dataclasses import dataclass
from typing import TYPE_CHECKING, ClassVar, override

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.hook import HookDefinitionError, HookRegistrationError
from tanuki.lib.queue import REACTIONS, SERIAL
from tanuki.proto import EventMatchProtocol
from tanuki.schema.events.base import Event
from tanuki.schema.reaction import Reaction
from tanuki.services.events import EventSink, EventStore

if TYPE_CHECKING:
    from tanuki.lib.runtime import TanukiRuntime

type Predicate = Callable[[Event], bool]
type Partition = Callable[[Event], str]
type HookMethod = Callable[..., Awaitable[None]]
type HookRun = Callable[[Event, HookContext], Awaitable[None]]


@dataclass(frozen=True)
class Schedule:
    name: str
    cron: str


@dataclass(frozen=True)
class HookContext:
    db: AsyncSession
    event: Event
    final_attempt: bool
    store: EventStore
    events: EventSink


@dataclass(frozen=True)
class HookSpec:
    event_type: type[Event]
    when: Predicate | None
    partition: Partition | None


@dataclass(frozen=True)
class Hook:
    name: str
    run: HookRun
    partition: Partition | None = None
    queue: str | None = None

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
        SPECS[method] = HookSpec(
            event_type=event_type,
            when=matches if when is not None else None,
            partition=partition_of if partition is not None else None,
        )
        return method

    return declare


class Hooks:
    name: ClassVar[str]
    schedules: ClassVar[tuple[Schedule, ...]] = ()
    bound: TanukiRuntime | None = None

    @property
    def runtime(self) -> TanukiRuntime:
        if self.bound is None:
            raise HookRegistrationError(f"{self.name!r} hasn't started")

        return self.bound

    def bind(self, runtime: TanukiRuntime) -> None:
        self.bound = runtime

    def bindings(self) -> list[Binding]:
        found: list[Binding] = []

        for method_name, method in inspect.getmembers(type(self), inspect.iscoroutinefunction):
            spec = SPECS.get(method)

            if spec is None:
                continue

            if len(inspect.signature(method).parameters) != len(("self", "event", "context")):
                raise HookDefinitionError(f"{type(self).__name__}.{method_name} must take event and context")

            found.append(
                Binding(
                    trigger=Trigger(event_type=spec.event_type, when=spec.when),
                    hook=Hook(
                        name=f"{self.name}.{method_name}",
                        run=getattr(self, method_name),
                        partition=spec.partition,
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

        self.owners.add(hooks.name)
        self.schedules.extend(hooks.schedules)

        for binding in hooks.bindings():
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
        self.sources = sources

    @override
    async def match(self, db: AsyncSession, event: Event) -> list[Reaction]:
        return [
            matched.reaction(event=event)
            for source in self.sources
            for matched in await source.match(db=db, event=event)
        ]

    def resolve(self, name: str) -> Hook | None:
        return next(
            (found for source in self.sources if (found := source.resolve(name=name)) is not None), None
        )
