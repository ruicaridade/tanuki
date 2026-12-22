import inspect
from collections.abc import Awaitable, Callable
from dataclasses import dataclass
from enum import StrEnum
from typing import Any, ClassVar, get_type_hints
from uuid import UUID

from pydantic import BaseModel, JsonValue, TypeAdapter

from tanuki.errors.tool import ToolDefinitionError
from tanuki.errors.workspace import WorkspaceMissingError
from tanuki.lib.engine.events import EventSink
from tanuki.lib.turns.participants import Participants
from tanuki.lib.turns.workspace import TurnWorkspace
from tanuki.models.bot import Bot
from tanuki.proto import WorkspaceFiles
from tanuki.schema.access import BotAccessLevel
from tanuki.schema.events.base import Event
from tanuki.schema.permission import ToolPermission
from tanuki.schema.tool import ToolImage, ToolNoInput

CORE_PLUGIN = "tanuki"

type ToolMethod = Callable[..., Awaitable[Any]]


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
    requires_workspace: bool
    level: BotAccessLevel
    external_write: bool | None


DECLARATIONS: dict[ToolMethod, ToolDeclaration] = {}


@dataclass(frozen=True)
class ToolContext:
    bot: Bot
    session_id: str
    actor_id: str
    memory_actor_id: str
    initiator_user_id: UUID | None
    participants: Participants
    origin: Event | None
    origin_plugin: str | None
    connected: frozenset[str]
    events: EventSink
    workspace: TurnWorkspace | None = None
    operation_id: UUID | None = None

    @property
    def files(self) -> WorkspaceFiles:
        if self.workspace is None:
            raise WorkspaceMissingError()

        return self.workspace

    @property
    def speaker_user_id(self) -> UUID | None:
        return self.initiator_user_id if set(self.participants) == {self.initiator_user_id} else None


@dataclass(frozen=True)
class ToolSpec:
    name: str
    description: str
    scope: ToolScope
    requires_workspace: bool
    level: BotAccessLevel
    external_write: bool
    input_model: type[BaseModel]
    input_parameter: str | None
    context_parameter: str | None
    output: TypeAdapter[Any]


class Tool:
    plugin: ClassVar[str] = CORE_PLUGIN
    grant: ClassVar[ToolGrant | None] = None
    external_write: ClassVar[bool] = True
    permissions: ClassVar[tuple[ToolPermission, ...]] = ()
    specs: ClassVar[dict[str, ToolSpec]] = {}

    def __init_subclass__(cls) -> None:
        super().__init_subclass__()
        cls.specs = {
            name: _read_method(tool_type=cls, name=name, method=method)
            for name, method in inspect.getmembers(cls, inspect.iscoroutinefunction)
            if not name.startswith("_") and name not in vars(Tool)
        }

        cls.permissions = tuple(
            ToolPermission(
                name=spec.name,
                description=spec.description,
                level=spec.level,
                external_write=spec.external_write,
            )
            for spec in cls.specs.values()
        )

    def available(self, context: ToolContext) -> list[ToolSpec]:
        return [
            spec
            for spec in self.specs.values()
            if (not spec.requires_workspace or context.workspace is not None)
            and _in_scope(plugin=self.plugin, scope=spec.scope, context=context)
        ]

    async def run(
        self, context: ToolContext, spec: ToolSpec, arguments: dict[str, JsonValue]
    ) -> str | ToolImage:
        parsed = spec.input_model.model_validate(arguments)
        call: dict[str, BaseModel | ToolContext] = {}

        if spec.input_parameter is not None:
            call[spec.input_parameter] = parsed

        if spec.context_parameter is not None:
            call[spec.context_parameter] = context

        result = await getattr(self, spec.name)(**call)

        if isinstance(result, ToolImage):
            return result

        return spec.output.dump_json(result).decode()


def tool[Method: ToolMethod](
    description: str,
    scope: ToolScope = ToolScope.ALWAYS,
    level: BotAccessLevel = BotAccessLevel.USE,
    external_write: bool | None = None,
    *,
    requires_workspace: bool = False,
) -> Callable[[Method], Method]:
    def register(method: Method) -> Method:
        DECLARATIONS[method] = ToolDeclaration(
            description=description,
            scope=scope,
            level=level,
            external_write=external_write,
            requires_workspace=requires_workspace,
        )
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

    input_parameter, input_model = inputs[0] if inputs else (None, ToolNoInput)

    return ToolSpec(
        name=name,
        description=declaration.description,
        scope=declaration.scope,
        requires_workspace=declaration.requires_workspace,
        level=declaration.level,
        external_write=tool_type.external_write
        if declaration.external_write is None
        else declaration.external_write,
        input_model=input_model,
        input_parameter=input_parameter,
        context_parameter=context_parameter,
        output=TypeAdapter(output),
    )
