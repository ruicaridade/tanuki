import inspect
from collections.abc import Awaitable, Callable
from dataclasses import dataclass
from typing import ClassVar, get_type_hints

from pydantic import BaseModel, TypeAdapter

from tanuki.errors.tool import ToolDefinitionError, ToolNotFoundError
from tanuki.models.bot import Bot
from tanuki.schema.bot import BotChannel
from tanuki.schema.harness import HarnessFunction, HarnessNoInput, HarnessToolCall

type ToolMethod = Callable[..., Awaitable[object]]

DESCRIPTIONS: dict[ToolMethod, str] = {}


@dataclass(frozen=True)
class ToolContext:
    bot: Bot
    session_id: str
    channel: BotChannel


@dataclass(frozen=True)
class ToolSpec:
    name: str
    description: str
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
    specs: ClassVar[dict[str, ToolSpec]] = {}

    def __init_subclass__(cls) -> None:
        super().__init_subclass__()
        cls.specs = {
            name: _read_method(tool_type=cls, name=name, method=method)
            for name, method in inspect.getmembers(cls, inspect.iscoroutinefunction)
            if not name.startswith("_") and name not in vars(Tool)
        }

    @classmethod
    def describe(cls) -> list[HarnessFunction]:
        return [spec.to_function() for spec in cls.specs.values()]

    async def run(self, context: ToolContext, call: HarnessToolCall) -> str:
        spec = self.specs.get(call.name)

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


def describe[Method: ToolMethod](description: str) -> Callable[[Method], Method]:
    def register(method: Method) -> Method:
        DESCRIPTIONS[method] = description
        return method

    return register


def _read_method(tool_type: type[Tool], name: str, method: ToolMethod) -> ToolSpec:
    description = DESCRIPTIONS.get(method)

    if description is None:
        raise ToolDefinitionError(f"{tool_type.__name__}.{name} needs @describe")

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
        description=description,
        input_model=input_model,
        input_parameter=input_parameter,
        context_parameter=context_parameter,
        output=TypeAdapter(output),
    )
