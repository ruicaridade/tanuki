from abc import ABC, abstractmethod
from collections.abc import Mapping, Sequence
from contextlib import AbstractAsyncContextManager
from typing import TYPE_CHECKING, ClassVar

from fastapi import APIRouter, Request
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.models.bot import Bot
from tanuki.plugin.base import Plugin
from tanuki.proto import SupportsCommands
from tanuki.schema.access import TurnInitiator
from tanuki.schema.events.base import Event
from tanuki.schema.identity import VerifiedIdentity
from tanuki.schema.skill import SkillGroup
from tanuki.schema.subscription import SubscriptionCreate
from tanuki.schema.turn import TurnInput
from tanuki.schema.workflow import WorkflowCodePolicy

if TYPE_CHECKING:
    from tanuki.lib.engine.events import EventSink


class SkillProvider(Plugin, ABC):
    @abstractmethod
    async def skill_groups(self, db: AsyncSession, bot: Bot) -> Sequence[SkillGroup]: ...


class RouterHost(Plugin, ABC):
    @abstractmethod
    def collect_routers(self, plugins: Mapping[str, Plugin]) -> Sequence[APIRouter]: ...


class IdentitySource(Plugin, ABC):
    browser_sign_in: ClassVar[str | None] = None

    @abstractmethod
    async def identify(self, request: Request) -> VerifiedIdentity | None: ...


class TurnSource(Plugin, ABC):
    show_instructions_to_editors: ClassVar[bool] = False
    internal: ClassVar[bool] = False

    @abstractmethod
    async def compose_turn(self, db: AsyncSession, event: Event, bot: Bot) -> TurnInput | None: ...

    @abstractmethod
    async def initiator(self, db: AsyncSession, event: Event) -> TurnInitiator | None: ...


class Observer(Plugin, ABC):
    def offers_signal(self, event_type: str) -> bool:
        return False

    supports_external_delivery: ClassVar[bool] = False

    async def related_event(self, events: EventSink, event: Event, bot: Bot) -> Event | None:
        return None

    @abstractmethod
    async def can_observe(self, db: AsyncSession, bot: Bot, draft: SubscriptionCreate) -> str | None: ...


class SandboxPlugin(Plugin, ABC):
    workflow_code: WorkflowCodePolicy | None = None

    @abstractmethod
    def workflow_workspace(self) -> AbstractAsyncContextManager[SupportsCommands]: ...
