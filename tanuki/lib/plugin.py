from abc import ABC, abstractmethod
from collections.abc import AsyncGenerator, Mapping, Sequence
from contextlib import asynccontextmanager
from dataclasses import dataclass, field
from pathlib import Path
from typing import TYPE_CHECKING, ClassVar

from fastapi import APIRouter, Request, Response
from pydantic_ai.messages import ModelMessage
from pydantic_ai.workspaces import WorkspaceBackend
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.plugin import PayloadTooLargeError
from tanuki.lib.hooks import Hooks
from tanuki.lib.models import BotModel, ModelChoice
from tanuki.models.bot import Bot
from tanuki.schema.access import TurnInitiator
from tanuki.schema.bot import BotThinking
from tanuki.schema.events.base import Event
from tanuki.schema.identity import VerifiedIdentity
from tanuki.schema.subscription import SubscriptionFilter
from tanuki.schema.turn import TurnInput

if TYPE_CHECKING:
    from tanuki.lib.runtime import TanukiRuntime
    from tanuki.tools.base import Tool, ToolContext


@dataclass
class PluginTurn:
    tools: list[Tool] = field(default_factory=list)
    instructions: str | None = None
    skills: list[Path] = field(default_factory=list)
    environment: dict[str, str] = field(default_factory=dict)
    secrets: dict[str, str] = field(default_factory=dict)
    messages: list[ModelMessage] = field(default_factory=list)


class Plugin(Hooks):
    events: ClassVar[tuple[type[Event], ...]] = ()
    bot_tools: ClassVar[Mapping[str, str]] = dict[str, str]()

    @asynccontextmanager
    async def lifespan(self, runtime: TanukiRuntime) -> AsyncGenerator[None]:
        yield

    def routers(self) -> list[APIRouter]:
        return []

    @asynccontextmanager
    async def turn(self, db: AsyncSession, context: ToolContext) -> AsyncGenerator[PluginTurn]:
        yield PluginTurn()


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


class EventSource(Plugin, ABC):
    @abstractmethod
    async def receive(self, request: Request, db: AsyncSession) -> Ingress: ...


class IdentitySource(Plugin, ABC):
    @abstractmethod
    async def identify(self, request: Request) -> VerifiedIdentity | None: ...


class TurnSource(Plugin, ABC):
    @abstractmethod
    async def compose_turn(self, db: AsyncSession, event: Event, bot: Bot) -> TurnInput: ...

    @abstractmethod
    async def initiator(self, db: AsyncSession, event: Event) -> TurnInitiator | None: ...


class Observer(Plugin, ABC):
    @abstractmethod
    async def can_observe(
        self, db: AsyncSession, bot: Bot, event_filter: SubscriptionFilter
    ) -> str | None: ...


class SandboxPlugin(Plugin, ABC):
    @abstractmethod
    async def attach(self, workspace_id: str | None) -> WorkspaceBackend: ...

    @abstractmethod
    def workspace_id(self, backend: WorkspaceBackend) -> str | None: ...

    @abstractmethod
    def facts(self) -> list[str]: ...


class ModelPlugin(Plugin, ABC):
    @abstractmethod
    def models(self) -> Sequence[ModelChoice]: ...

    @abstractmethod
    def model(self, model_id: str, thinking: BotThinking) -> BotModel: ...
