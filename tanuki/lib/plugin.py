from abc import abstractmethod
from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from dataclasses import dataclass, field
from pathlib import Path
from typing import TYPE_CHECKING, ClassVar, Protocol, runtime_checkable

from fastapi import APIRouter, Request, Response
from pydantic_ai.messages import ModelMessage
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.plugin import PayloadTooLargeError
from tanuki.lib.hooks import Hooks
from tanuki.models.bot import Bot
from tanuki.schema.events.base import Event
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
    messages: list[ModelMessage] = field(default_factory=list)


class Plugin(Hooks):
    events: ClassVar[tuple[type[Event], ...]] = ()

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
