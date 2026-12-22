import inspect
from abc import ABC, abstractmethod
from collections.abc import Awaitable, Callable, Mapping, Sequence
from contextlib import AbstractAsyncContextManager
from dataclasses import dataclass, replace
from functools import partial
from typing import TYPE_CHECKING, Any, ClassVar, override
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.hook import HookDefinitionError, HookRegistrationError
from tanuki.lib.engine.events import EventSink, EventStore
from tanuki.lib.engine.injection import bind_hook, inject
from tanuki.lib.engine.queue import PARALLEL, SERIAL
from tanuki.proto import EventMatchProtocol
from tanuki.schema.events.base import Event
from tanuki.schema.events.tanuki import HookFailed
from tanuki.schema.hook import HookRun

if TYPE_CHECKING:
    from tanuki.lib.context import PluginContext, TanukiContext
    from tanuki.lib.engine.checkpoints import Journal

MAX_HOOK_NAME = 200

type Predicate = Callable[[Event], bool]
type OwnedPredicate = Callable[[Any, Event], bool]
type Partition = Callable[[Event], str]
type Priority = Callable[[Event], int | None]
type HookMethod = Callable[..., Awaitable[None]]
type HookFunction = Callable[[Event, HookContext], Awaitable[None]]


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
    journal: Journal | None = None
    operation_id: UUID | None = None

    @property
    def checkpoints(self) -> Journal:
        if self.journal is None:
            raise HookDefinitionError("only a checkpointed hook can save its progress")

        return self.journal


@dataclass(frozen=True)
class HookSpec:
    name: str
    event_type: type[Event]
    when: OwnedPredicate | None
    partition: Partition | None
    priority: Priority | None
    external_write: bool
    checkpointed: bool
    silent_failure: bool


@dataclass(frozen=True)
class Hook:
    name: str
    run: HookFunction
    partition: Partition | None = None
    priority: Priority | None = None
    queue: str | None = None
    external_write: bool = False
    checkpointed: bool = False
    silent_failure: bool = False
    subscription_id: UUID | None = None

    def run_for(self, event: Event) -> HookRun:
        return HookRun(
            hook=self.name,
            queue=self.queue or (PARALLEL if self.partition is None else SERIAL),
            partition=None if self.partition is None else self.partition(event),
            priority=None if self.priority is None else self.priority(event),
        )


@dataclass(frozen=True)
class Trigger:
    event_type: type[Event]
    when: Predicate | None

    def matches(self, event: Event) -> bool:
        return isinstance(event, self.event_type) and (self.when is None or self.when(event))


@dataclass(frozen=True)
class HookDeclaration:
    trigger: Trigger
    hook: Hook


SPECS: dict[HookMethod, HookSpec] = {}


def hook[Method: HookMethod, Matched: Event](
    event_type: type[Matched],
    *,
    name: str,
    external_write: bool = False,
    checkpointed: bool = False,
    silent_failure: bool = False,
    when: Callable[[Matched], bool] | None = None,
    accepts: Callable[[Any, Matched], bool] | None = None,
    partition: Callable[[Matched], str] | None = None,
    priority: Callable[[Matched], int | None] | None = None,
) -> Callable[[Method], Method]:
    def matches(owner: Any, event: Event) -> bool:
        return (
            isinstance(event, event_type)
            and (when is None or when(event))
            and (accepts is None or accepts(owner, event))
        )

    def partition_of(event: Event) -> str:
        if partition is None or not isinstance(event, event_type):
            raise HookDefinitionError(f"{event.type} can't be partitioned as {event_type.type}")

        return partition(event)

    def priority_of(event: Event) -> int | None:
        return priority(event) if priority is not None and isinstance(event, event_type) else None

    def declare(method: Method) -> Method:
        if not name or method in SPECS:
            raise HookDefinitionError("a method needs one named hook")

        SPECS[method] = HookSpec(
            name=name,
            event_type=event_type,
            external_write=external_write,
            checkpointed=checkpointed,
            silent_failure=silent_failure,
            when=None if when is None and accepts is None else matches,
            partition=partition_of if partition is not None else None,
            priority=priority_of if priority is not None else None,
        )
        return method

    return declare


class Hooks(ABC):
    schedules: ClassVar[tuple[Schedule, ...]] = ()
    previous_names: ClassVar[tuple[str, ...]] = ()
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

    def target_of(self, name: str, prefix: str) -> UUID | None:
        owner, _, local = name.partition(".")

        if owner not in (self.name, *self.previous_names) or not local.startswith(prefix):
            return None

        try:
            return UUID(local.removeprefix(prefix))
        except ValueError:
            return None

    def declarations(self) -> list[HookDeclaration]:
        found: list[HookDeclaration] = []

        for method_name, method in inspect.getmembers(type(self), inspect.iscoroutinefunction):
            spec = SPECS.get(method)

            if spec is None:
                continue

            found.append(
                HookDeclaration(
                    trigger=Trigger(
                        event_type=spec.event_type,
                        when=None if spec.when is None else partial(spec.when, self),
                    ),
                    hook=Hook(
                        name=f"{self.name}.{spec.name}",
                        run=bind_hook(owner=self, method=getattr(self, method_name)),
                        partition=spec.partition,
                        priority=spec.priority,
                        external_write=spec.external_write,
                        checkpointed=spec.checkpointed,
                        silent_failure=spec.silent_failure,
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
        self.declared: dict[str, HookDeclaration] = {}
        self.previous: dict[str, HookDeclaration] = {}
        self.schedules: list[Schedule] = []

    def add(self, hooks: Hooks) -> None:
        if hooks.name in self.owners:
            raise HookRegistrationError(f"hooks named {hooks.name!r} are already registered")

        declarations = hooks.declarations()
        names = [declaration.hook.name for declaration in declarations]
        aliases = {
            f"{previous}.{declaration.hook.name.removeprefix(f'{hooks.name}.')}": declaration
            for previous in hooks.previous_names
            for declaration in declarations
        }
        schedules = [schedule.name for schedule in (*self.schedules, *hooks.schedules)]

        if any(len(name) > MAX_HOOK_NAME or name.startswith("subscription:") for name in names):
            raise HookRegistrationError(f"invalid hook name in {hooks.name!r}")

        if len(set(names)) != len(names) or self.declared.keys() & set(names):
            raise HookRegistrationError(f"duplicate hook in {hooks.name!r}")

        if self.previous.keys() & {*names, *aliases} or self.declared.keys() & aliases.keys():
            raise HookRegistrationError(f"a hook in {hooks.name!r} takes the previous name of another")

        if len(set(schedules)) != len(schedules):
            raise HookRegistrationError(f"duplicate schedule in {hooks.name!r}")

        self.owners.add(hooks.name)
        self.schedules.extend(hooks.schedules)

        self.declared.update({declaration.hook.name: declaration for declaration in declarations})
        self.previous.update(aliases)

    @override
    async def match(self, db: AsyncSession, event: Event) -> list[Hook]:
        return [
            declaration.hook
            for declaration in self.declared.values()
            if declaration.trigger.matches(event=event)
        ]

    @override
    def resolve(self, name: str) -> Hook | None:
        declaration = self.declared.get(name) or self.previous.get(name)
        return None if declaration is None else replace(declaration.hook, name=name)


class HookRegistry(EventMatchProtocol):
    def __init__(self, sources: Sequence[HookSource]) -> None:
        self.sources = list(sources)

    @override
    async def match(self, db: AsyncSession, event: Event) -> list[HookRun]:
        return [
            matched.run_for(event=event)
            for source in self.sources
            for matched in await source.match(db=db, event=event)
            if not isinstance(event, HookFailed) or matched.name != event.hook
        ]

    def resolve(self, name: str) -> Hook | None:
        return next(
            (found for source in self.sources if (found := source.resolve(name=name)) is not None), None
        )
