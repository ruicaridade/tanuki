import inspect
from annotationlib import Format
from collections.abc import AsyncGenerator, Awaitable, Callable, Mapping
from contextlib import AsyncExitStack, asynccontextmanager
from typing import TYPE_CHECKING, Any, cast

from fastapi.params import Depends

from tanuki.errors.hook import HookDefinitionError
from tanuki.lib.context import TanukiContext
from tanuki.lib.engine.events import EventSink
from tanuki.lib.state import get_event_sink, get_session, get_tanuki
from tanuki.schema.events.base import Event

if TYPE_CHECKING:
    from tanuki.lib.engine.hooks import HookContext, HookFunction, HookMethod, Hooks

type Provider = Callable[..., Any]

SUPPLIED: frozenset[Provider] = frozenset({get_tanuki, get_session, get_event_sink})


def bind_hook(owner: Hooks, method: HookMethod) -> HookFunction:
    parameters = _parameters(method)
    if [item.name for item in parameters[:2]] != ["event", "context"] or any(
        item.kind != inspect.Parameter.POSITIONAL_OR_KEYWORD for item in parameters[:2]
    ):
        raise HookDefinitionError(f"{method} must take event and context first")

    providers = _providers(parameters=parameters[2:], consumer=method)
    if not providers:
        return method

    _validate(providers=providers, checked=set(SUPPLIED))

    async def run(event: Event, context: HookContext) -> None:
        async with AsyncExitStack() as stack:
            injector = Injector(tanuki=owner.started, events=context.events, stack=stack)
            await method(event=event, context=context, **await injector.resolve(providers=providers))

    return run


@asynccontextmanager
async def inject[Value](
    provider: Callable[..., Awaitable[Value]],
    tanuki: TanukiContext,
    events: EventSink,
    overrides: Mapping[Provider, Provider] | None = None,
) -> AsyncGenerator[Value]:
    async with AsyncExitStack() as stack:
        injector = Injector(tanuki=tanuki, events=events, stack=stack, overrides=overrides)
        yield cast(Value, await injector.provide(provider=provider))


class Injector:
    def __init__(
        self,
        tanuki: TanukiContext,
        events: EventSink,
        stack: AsyncExitStack,
        overrides: Mapping[Provider, Provider] | None = None,
    ) -> None:
        self.overrides = {**(overrides or {}), **tanuki.app.dependency_overrides}
        self.stack = stack
        self.values: dict[Provider, Any] = {
            get_tanuki: tanuki,
            get_session: events.db,
            get_event_sink: events,
        }

    async def resolve(self, providers: Mapping[str, Provider]) -> dict[str, Any]:
        return {name: await self.provide(provider=provider) for name, provider in providers.items()}

    async def provide(self, provider: Provider) -> Any:
        if provider not in self.values:
            self.values[provider] = await self._build(provider=self.overrides.get(provider, provider))

        return self.values[provider]

    async def _build(self, provider: Provider) -> Any:
        values = await self.resolve(providers=_dependencies(provider))

        if inspect.isasyncgenfunction(provider):
            return await self.stack.enter_async_context(asynccontextmanager(provider)(**values))

        value = provider(**values)
        return await value if inspect.isawaitable(value) else value


def _validate(providers: Mapping[str, Provider], checked: set[Provider]) -> None:
    for provider in providers.values():
        if provider in checked:
            continue

        checked.add(provider)
        _validate(providers=_dependencies(provider), checked=checked)


def _dependencies(provider: Provider) -> dict[str, Provider]:
    return _providers(parameters=_parameters(provider), consumer=provider)


def _parameters(function: Provider) -> list[inspect.Parameter]:
    return list(inspect.signature(function, annotation_format=Format.FORWARDREF).parameters.values())


def _providers(parameters: list[inspect.Parameter], consumer: Provider) -> dict[str, Provider]:
    found: dict[str, Provider] = {}

    for parameter in parameters:
        declared = [
            item.dependency
            for item in getattr(parameter.annotation, "__metadata__", ())
            if isinstance(item, Depends) and item.dependency is not None
        ]

        if len(declared) != 1:
            raise HookDefinitionError(f"{consumer} must declare {parameter.name} with Annotated and Depends")

        found[parameter.name] = declared[0]

    return found
