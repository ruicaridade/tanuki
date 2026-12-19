import inspect
from collections.abc import AsyncGenerator, Awaitable, Callable, Mapping
from contextlib import AsyncExitStack, asynccontextmanager
from functools import partial
from types import SimpleNamespace
from typing import TYPE_CHECKING, Annotated, cast

from fastapi import Depends, Request
from fastapi.dependencies.models import Dependant
from fastapi.dependencies.utils import SolvedDependency, get_dependant, solve_dependencies
from fastapi.exceptions import FastAPIError
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.hook import HookDefinitionError
from tanuki.lib.events import EventSink
from tanuki.lib.runtime import TanukiRuntime
from tanuki.lib.state import get_event_sink, get_runtime, get_session
from tanuki.schema.events.base import Event

if TYPE_CHECKING:
    from tanuki.lib.hooks import HookContext, HookMethod, HookRun, Hooks


def bind_hook(owner: Hooks, method: HookMethod) -> HookRun:
    parameters = list(inspect.signature(method).parameters.values())
    if [item.name for item in parameters[:2]] != ["event", "context"] or any(
        item.kind != inspect.Parameter.POSITIONAL_OR_KEYWORD for item in parameters[:2]
    ):
        raise HookDefinitionError(f"{method} must take event and context first")

    if not parameters[2:]:
        return method

    try:
        dependencies = get_dependant(path="/", call=partial(method, None, None))
    except FastAPIError as error:
        raise HookDefinitionError(f"Invalid dependencies for {method}") from error

    _validate(dependencies=dependencies)

    async def run(event: Event, context: HookContext) -> None:
        async with _solve(dependencies=dependencies, runtime=owner.runtime, events=context.events) as solved:
            await method(event=event, context=context, **solved.values)

    return run


def _validate(dependencies: Dependant) -> None:
    if dependencies.call is None or dependencies.call is get_runtime:
        return

    parameters = inspect.signature(dependencies.call).parameters
    if list(parameters) != [item.name for item in dependencies.dependencies]:
        raise HookDefinitionError(f"{dependencies.call} must use Depends for all hook dependencies")

    for dependency in dependencies.dependencies:
        _validate(dependencies=dependency)


@asynccontextmanager
async def inject[Value](
    provider: Callable[..., Awaitable[Value]],
    runtime: TanukiRuntime,
    events: EventSink,
    overrides: Mapping[Callable[..., object], Callable[..., object]] | None = None,
) -> AsyncGenerator[Value]:
    async def receive(value: Annotated[Value, Depends(provider)]) -> Value:
        return value

    dependencies = get_dependant(path="/", call=receive)
    _validate(dependencies=dependencies)
    async with _solve(dependencies=dependencies, runtime=runtime, events=events, local=overrides) as solved:
        yield cast(Value, solved.values["value"])


@asynccontextmanager
async def _solve(
    dependencies: Dependant,
    runtime: TanukiRuntime,
    events: EventSink,
    local: Mapping[Callable[..., object], Callable[..., object]] | None = None,
) -> AsyncGenerator[SolvedDependency]:
    async def session() -> AsyncSession:
        return events.db

    async def sink() -> EventSink:
        return events

    overrides = SimpleNamespace(
        dependency_overrides={
            **(local or {}),
            **runtime.app.dependency_overrides,
            get_session: session,
            get_event_sink: sink,
        }
    )

    async with AsyncExitStack() as request_stack, AsyncExitStack() as function_stack:
        request = Request(
            {
                "type": "http",
                "app": runtime.app,
                "state": {"runtime": runtime},
                "headers": [],
                "query_string": b"",
                "fastapi_inner_astack": request_stack,
                "fastapi_function_astack": function_stack,
            }
        )
        solved = await solve_dependencies(
            request=request,
            dependant=dependencies,
            dependency_overrides_provider=overrides,
            async_exit_stack=request_stack,
            embed_body_fields=False,
        )
        if solved.errors:
            raise HookDefinitionError(f"Unable to resolve dependencies for {dependencies.call}")

        yield solved
