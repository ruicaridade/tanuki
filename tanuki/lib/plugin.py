import inspect
from abc import abstractmethod
from collections.abc import AsyncGenerator, Awaitable, Callable, Sequence
from contextlib import asynccontextmanager
from dataclasses import dataclass, field
from datetime import datetime, timedelta
from typing import TYPE_CHECKING, ClassVar, Protocol, override, runtime_checkable

from fastapi import APIRouter, Request, Response
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.plugin import HookDefinitionError, PayloadTooLargeError, PluginRegistrationError
from tanuki.lib.tracing import current_trace_parent
from tanuki.models.bot import Bot
from tanuki.proto.event import EventLookupProtocol, EventSinkProtocol
from tanuki.schema.events.base import Event
from tanuki.schema.invocation import ConcurrencyKey
from tanuki.schema.subscription import SubscriptionFilter
from tanuki.schema.turn import TurnInput

if TYPE_CHECKING:
    from tanuki.lib.runtime import TanukiRuntime
    from tanuki.tools.base import Tool

DEFAULT_ATTEMPTS = 4

type KeyFunction = Callable[[Event], list[ConcurrencyKey]]
type Predicate = Callable[[Event], bool]
type HookMethod = Callable[..., Awaitable[None]]
type HandlerRun = Callable[[Event, HookContext], Awaitable[None]]


@dataclass(frozen=True)
class Schedule:
    name: str
    every: timedelta


@dataclass(frozen=True)
class HookSpec:
    event_type: type[Event]
    when: Predicate | None
    keys: KeyFunction | None
    attempts: int


HOOKS: dict[HookMethod, HookSpec] = {}


class Retry(Exception):
    def __init__(self, reason: str, at: datetime | None = None) -> None:
        super().__init__(reason)
        self.reason = reason
        self.at = at


class Fail(Exception):
    def __init__(self, reason: str) -> None:
        super().__init__(reason)
        self.reason = reason


@dataclass
class HookContext(EventSinkProtocol):
    db: AsyncSession
    event: Event
    attempt: int
    max_attempts: int
    events: EventLookupProtocol
    emitted: list[tuple[Event, datetime | None]] = field(default_factory=list)

    @property
    def final_attempt(self) -> bool:
        return self.attempt >= self.max_attempts

    @override
    async def emit(self, event: Event, available_at: datetime | None = None) -> None:
        linked = event.model_copy(
            update={
                "causation_id": event.causation_id or self.event.id,
                "correlation_id": event.correlation_id or self.event.chain_id,
                "trace_parent": event.trace_parent or current_trace_parent(),
                "hops": max(event.hops, self.event.hops),
            },
        )
        self.emitted.append((linked, available_at))


@dataclass(frozen=True)
class Handler:
    name: str
    plugin: str
    event_type: type[Event]
    when: Predicate | None
    keys: KeyFunction | None
    attempts: int
    run: HandlerRun

    def matches(self, event: Event) -> bool:
        return isinstance(event, self.event_type) and (self.when is None or self.when(event))

    def plan_keys(self, event: Event) -> list[ConcurrencyKey]:
        return [] if self.keys is None else self.keys(event)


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

    def register(method: Method) -> Method:
        HOOKS[method] = HookSpec(
            event_type=event_type,
            when=matches if when is not None else None,
            keys=plan if keys is not None else None,
            attempts=attempts,
        )
        return method

    return register


class Plugin:
    name: ClassVar[str]
    events: ClassVar[tuple[type[Event], ...]] = ()
    schedules: ClassVar[tuple[Schedule, ...]] = ()
    bound: TanukiRuntime | None = None

    @property
    def runtime(self) -> TanukiRuntime:
        if self.bound is None:
            raise PluginRegistrationError(f"plugin {self.name!r} hasn't started")

        return self.bound

    def bind(self, runtime: TanukiRuntime) -> None:
        self.bound = runtime

    @asynccontextmanager
    async def lifespan(self, runtime: TanukiRuntime) -> AsyncGenerator[None]:
        yield

    def routers(self) -> list[APIRouter]:
        return []

    def tools(self, db: AsyncSession, runtime: TanukiRuntime) -> list[Tool]:
        return []

    def handlers(self) -> list[Handler]:
        found: list[Handler] = []

        for method_name, method in inspect.getmembers(type(self), inspect.iscoroutinefunction):
            spec = HOOKS.get(method)

            if spec is None:
                continue

            if len(inspect.signature(method).parameters) != len(("self", "event", "context")):
                raise HookDefinitionError(f"{type(self).__name__}.{method_name} must take event and context")

            found.append(
                Handler(
                    name=f"{self.name}.{method_name}",
                    plugin=self.name,
                    event_type=spec.event_type,
                    when=spec.when,
                    keys=spec.keys,
                    attempts=spec.attempts,
                    run=getattr(self, method_name),
                ),
            )

        return found


@dataclass(frozen=True)
class Ingress:
    response: Response
    events: list[Event]


async def read_body(request: Request, limit: int) -> bytes:
    declared = request.headers.get("content-length")

    if declared is not None and declared.isdigit() and int(declared) > limit:
        raise PayloadTooLargeError(limit=limit)

    body = bytearray()

    async for chunk in request.stream():
        body.extend(chunk)

        if len(body) > limit:
            raise PayloadTooLargeError(limit=limit)

    return bytes(body)


@runtime_checkable
class EventSource(Protocol):
    @abstractmethod
    async def receive(self, request: Request, db: AsyncSession) -> Ingress: ...


@runtime_checkable
class TurnSource(Protocol):
    @abstractmethod
    async def compose_turn(self, db: AsyncSession, event: Event, bot: Bot) -> TurnInput: ...


@runtime_checkable
class Observer(Protocol):
    @abstractmethod
    async def can_observe(
        self, db: AsyncSession, bot: Bot, event_filter: SubscriptionFilter
    ) -> str | None: ...
