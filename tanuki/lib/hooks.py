import inspect
from abc import ABC, abstractmethod
from collections.abc import Awaitable, Callable, Sequence
from dataclasses import dataclass
from datetime import datetime, timedelta
from typing import TYPE_CHECKING, ClassVar, override

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.hook import HookDefinitionError, HookRegistrationError
from tanuki.proto import EventMatchProtocol
from tanuki.schema.events.base import Event
from tanuki.schema.invocation import ConcurrencyKey, InvocationPlan
from tanuki.services.events import EventSink, EventStore

if TYPE_CHECKING:
    from tanuki.lib.runtime import TanukiRuntime

DEFAULT_ATTEMPTS = 4

type KeyFunction = Callable[[Event], list[ConcurrencyKey]]
type Predicate = Callable[[Event], bool]
type HookMethod = Callable[..., Awaitable[None]]
type HookRun = Callable[[Event, HookContext], Awaitable[None]]


@dataclass(frozen=True)
class Schedule:
    name: str
    every: timedelta


class Retry(Exception):
    def __init__(self, reason: str, at: datetime | None = None) -> None:
        super().__init__(reason)
        self.reason = reason
        self.at = at


class Fail(Exception):
    def __init__(self, reason: str) -> None:
        super().__init__(reason)
        self.reason = reason


@dataclass(frozen=True)
class HookContext:
    db: AsyncSession
    event: Event
    attempt: int
    max_attempts: int
    store: EventStore
    events: EventSink

    @property
    def final_attempt(self) -> bool:
        return self.attempt >= self.max_attempts


@dataclass(frozen=True)
class HookSpec:
    event_type: type[Event]
    when: Predicate | None
    keys: KeyFunction | None
    attempts: int


@dataclass(frozen=True)
class Hook:
    name: str
    run: HookRun
    attempts: int = DEFAULT_ATTEMPTS
    keys: KeyFunction | None = None

    def plan(self, event: Event) -> InvocationPlan:
        return InvocationPlan(
            handler=self.name,
            keys=[] if self.keys is None else self.keys(event),
            max_attempts=self.attempts,
        )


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
    keys: Callable[[Matched], Sequence[ConcurrencyKey]] | None = None,
    attempts: int = DEFAULT_ATTEMPTS,
) -> Callable[[Method], Method]:
    def matches(event: Event) -> bool:
        return isinstance(event, event_type) and (when is None or when(event))

    def plan(event: Event) -> list[ConcurrencyKey]:
        return list(keys(event)) if keys is not None and isinstance(event, event_type) else []

    def declare(method: Method) -> Method:
        SPECS[method] = HookSpec(
            event_type=event_type,
            when=matches if when is not None else None,
            keys=plan if keys is not None else None,
            attempts=attempts,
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
                        attempts=spec.attempts,
                        keys=spec.keys,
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
        self.schedules: dict[str, timedelta] = {}

    def add(self, hooks: Hooks) -> None:
        if hooks.name in self.owners:
            raise HookRegistrationError(f"hooks named {hooks.name!r} are already registered")

        self.owners.add(hooks.name)

        for binding in hooks.bindings():
            self.bindings[binding.hook.name] = binding

        for schedule in hooks.schedules:
            self.schedules[schedule.name] = schedule.every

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
    async def match(self, db: AsyncSession, event: Event) -> list[InvocationPlan]:
        return [
            matched.plan(event=event)
            for source in self.sources
            for matched in await source.match(db=db, event=event)
        ]

    def resolve(self, name: str) -> Hook | None:
        return next(
            (found for source in self.sources if (found := source.resolve(name=name)) is not None), None
        )
