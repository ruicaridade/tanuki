import inspect
from collections.abc import Awaitable, Callable
from dataclasses import dataclass
from enum import StrEnum
from typing import ClassVar, get_type_hints

from pydantic import BaseModel, TypeAdapter

from tanuki.errors.tool import ToolDefinitionError, ToolNotFoundError
from tanuki.models.bot import Bot
from tanuki.proto.event import EventSinkProtocol
from tanuki.schema.events.base import Event
from tanuki.schema.harness import HarnessFunction, HarnessNoInput, HarnessToolCall

CORE_PLUGIN = "tanuki"

type ToolMethod = Callable[..., Awaitable[object]]


class ToolGrant(StrEnum):
    BOT_BUILDER = "bot_builder"


class ToolScope(StrEnum):
    ALWAYS = "always"
    EVENT = "event"
    ORIGIN = "origin"
    CONNECTED = "connected"


@dataclass(frozen=True)
class ToolDeclaration:
    description: str
    scope: ToolScope


DECLARATIONS: dict[ToolMethod, ToolDeclaration] = {}


@dataclass(frozen=True)
class ToolContext:
    bot: Bot
    session_id: str
    actor_id: str
    memory_actor_id: str
    origin: Event | None
    origin_plugin: str | None
    connected: frozenset[str]
    events: EventSinkProtocol


@dataclass(frozen=True)
class ToolSpec:
    name: str
    description: str
    scope: ToolScope
    input_model: type[BaseModel]
    input_parameter: str | None
    context_parameter: str | None
    output: TypeAdapter[object]

    def to_function(self) -> HarnessFunction:
        return HarnessFunction(
            name=self.name,
            description=self.description,
            input_schema=self.input_model.model_json_schema(),
        )


class Tool:
    plugin: ClassVar[str] = CORE_PLUGIN
    grant: ClassVar[ToolGrant | None] = None
    specs: ClassVar[dict[str, ToolSpec]] = {}

    def __init_subclass__(cls) -> None:
        super().__init_subclass__()
        cls.specs = {
            name: _read_method(tool_type=cls, name=name, method=method)
            for name, method in inspect.getmembers(cls, inspect.iscoroutinefunction)
            if not name.startswith("_") and name not in vars(Tool)
        }

    def available(self, context: ToolContext) -> list[ToolSpec]:
        return [
            spec
            for spec in self.specs.values()
            if _in_scope(plugin=self.plugin, scope=spec.scope, context=context)
        ]

    async def run(self, context: ToolContext, call: HarnessToolCall) -> str:
        spec = next((spec for spec in self.available(context=context) if spec.name == call.name), None)

        if spec is None:
            raise ToolNotFoundError(bot=context.bot.name, name=call.name)

        parsed = spec.input_model.model_validate_json(call.arguments or "{}")
        arguments: dict[str, object] = {}

        if spec.input_parameter is not None:
            arguments[spec.input_parameter] = parsed

        if spec.context_parameter is not None:
            arguments[spec.context_parameter] = context

        result = await getattr(self, spec.name)(**arguments)
        return spec.output.dump_json(result).decode()


def tool[Method: ToolMethod](
    description: str, scope: ToolScope = ToolScope.ALWAYS
) -> Callable[[Method], Method]:
    def register(method: Method) -> Method:
        DECLARATIONS[method] = ToolDeclaration(description=description, scope=scope)
        return method

    return register


def _in_scope(plugin: str, scope: ToolScope, context: ToolContext) -> bool:
    match scope:
        case ToolScope.ALWAYS:
            return True
        case ToolScope.EVENT:
            return context.origin is not None
        case ToolScope.ORIGIN:
            return context.origin_plugin == plugin
        case ToolScope.CONNECTED:
            return plugin in context.connected


def _read_method(tool_type: type[Tool], name: str, method: ToolMethod) -> ToolSpec:
    declaration = DECLARATIONS.get(method)

    if declaration is None:
        raise ToolDefinitionError(f"{tool_type.__name__}.{name} needs @tool")

    hints = get_type_hints(method)
    output = hints.pop("return", None)
    context_parameter = next((parameter for parameter, hint in hints.items() if hint is ToolContext), None)
    inputs = [(parameter, hint) for parameter, hint in hints.items() if hint is not ToolContext]

    if len(inputs) > 1 or any(
        not (inspect.isclass(hint) and issubclass(hint, BaseModel)) for _, hint in inputs
    ):
        raise ToolDefinitionError(
            f"{tool_type.__name__}.{name} must take at most one schema besides ToolContext"
        )

    input_parameter, input_model = inputs[0] if inputs else (None, HarnessNoInput)

    return ToolSpec(
        name=name,
        description=declaration.description,
        scope=declaration.scope,
        input_model=input_model,
        input_parameter=input_parameter,
        context_parameter=context_parameter,
        output=TypeAdapter(output),
    )
