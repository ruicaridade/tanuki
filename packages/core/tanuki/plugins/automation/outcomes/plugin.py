from collections.abc import AsyncGenerator
from contextlib import asynccontextmanager
from typing import ClassVar, Literal, override
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.hooks import HookContext, hook
from tanuki.lib.injection import inject
from tanuki.lib.plugin import Plugin, PluginTurn
from tanuki.lib.state import Database
from tanuki.plugins.automation.outcomes import queries
from tanuki.plugins.automation.outcomes.events import ExpectationCreated, ObservationRecorded
from tanuki.plugins.automation.outcomes.proto import OutcomeProtocol
from tanuki.plugins.automation.outcomes.schema import ObservationCreate
from tanuki.plugins.automation.outcomes.service import OutcomeService
from tanuki.plugins.automation.outcomes.tools import OutcomeTool
from tanuki.schema.events.base import Event, ReplyReaction
from tanuki.schema.events.bot import BotDeleted, BotTurnRequested
from tanuki.schema.workflow import WorkflowReceiptMixin
from tanuki.tools.base import ToolContext


async def get_outcomes(db: Database) -> OutcomeProtocol:
    return OutcomeService(db=db)


class OutcomesPlugin(Plugin):
    permissions = OutcomeTool.permissions
    name: ClassVar[str] = "outcomes"
    events: ClassVar[tuple[type[Event], ...]] = (ExpectationCreated, ObservationRecorded)

    @asynccontextmanager
    @override
    async def turn(self, db: AsyncSession, context: ToolContext) -> AsyncGenerator[PluginTurn]:
        async with inject(provider=get_outcomes, runtime=self.runtime, events=context.events) as outcomes:
            yield PluginTurn(tools=[OutcomeTool(outcomes=outcomes)])

    @hook(ReplyReaction, name="reaction")
    async def reaction(self, event: ReplyReaction, context: HookContext) -> None:
        change = "added" if event.added else "removed"
        await self._observe(
            context=context,
            bot_id=event.bot_id,
            request_id=event.request_id,
            source="human",
            text=f"Reply reaction {change} {event.emoji}",
        )

    @hook(Event, name="receipt", when=lambda event: isinstance(event, WorkflowReceiptMixin))
    async def receipt(self, event: Event, context: HookContext) -> None:
        if not isinstance(event, WorkflowReceiptMixin) or event.causation_id is None:
            return
        parent = await context.store.get_event(db=context.db, event_id=event.causation_id)
        if parent and not isinstance(parent, BotTurnRequested) and parent.causation_id:
            parent = await context.store.get_event(db=context.db, event_id=parent.causation_id)
        if isinstance(parent, BotTurnRequested) and parent.bot_id == event.bot_id:
            await self._observe(
                context=context,
                bot_id=event.bot_id,
                request_id=parent.id,
                source="integration",
                text=f"Integration reported {event.type}",
            )

    async def _observe(
        self,
        *,
        context: HookContext,
        bot_id: UUID,
        request_id: UUID,
        source: Literal["human", "integration"],
        text: str,
    ) -> None:
        identifiers = await queries.list_reply_expectations(
            db=context.db, bot_id=bot_id, request_id=request_id
        )
        for identifier in identifiers:
            observation = ObservationRecorded(
                bot_id=bot_id,
                source=source,
                source_id=context.event.id,
                draft=ObservationCreate(
                    outcome_id=identifier,
                    result="unknown",
                    observation=text,
                ),
            )
            await queries.create_observation(db=context.db, event=observation)
            await context.events.emit(event=observation)

    @hook(BotDeleted, name="forget")
    async def forget(self, event: BotDeleted, context: HookContext) -> None:
        await queries.delete_expectations(db=context.db, bot_id=event.bot_id)
