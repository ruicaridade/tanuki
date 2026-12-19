from typing import override
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.memory import PUBLIC_MEMORY_ACTOR
from tanuki.plugins.automation.outcomes import queries
from tanuki.plugins.automation.outcomes.errors import OutcomeUnavailableError
from tanuki.plugins.automation.outcomes.events import ExpectationCreated, ObservationRecorded
from tanuki.plugins.automation.outcomes.proto import OutcomeProtocol
from tanuki.plugins.automation.outcomes.schema import (
    ObservationCreate,
    ObservationDetail,
    OutcomeCreate,
    OutcomeDetail,
    OutcomeSearch,
)
from tanuki.schema.events.bot import BotTurnRequested
from tanuki.tools.base import ToolContext


def _request(context: ToolContext) -> UUID:
    if not isinstance(context.events.cause, BotTurnRequested):
        raise OutcomeUnavailableError("A turn is required")
    return context.events.cause.id


class OutcomeService(OutcomeProtocol):
    def __init__(self, db: AsyncSession) -> None:
        self.db = db

    @override
    async def track(self, context: ToolContext, draft: OutcomeCreate) -> OutcomeDetail:
        event = ExpectationCreated(
            bot_id=context.bot.id,
            memory_actor_id=context.memory_actor_id,
            request_id=_request(context=context),
            draft=draft,
        )
        row = await queries.create_expectation(db=self.db, event=event)
        await context.events.emit(event=event)
        return OutcomeDetail.model_validate(row, from_attributes=True)

    @override
    async def record(self, context: ToolContext, draft: ObservationCreate) -> ObservationDetail:
        found = await queries.list_expectations(
            db=self.db,
            bot_id=context.bot.id,
            actors=(context.memory_actor_id,),
            limit=1,
            subject=None,
            outcome_id=draft.outcome_id,
        )
        if not found:
            raise OutcomeUnavailableError("Record evidence in the original visibility scope")
        event = ObservationRecorded(
            bot_id=context.bot.id, source="model", source_id=_request(context=context), draft=draft
        )
        row = await queries.create_observation(db=self.db, event=event)
        await context.events.emit(event=event)
        return ObservationDetail.model_validate(row, from_attributes=True)

    @override
    async def search(self, context: ToolContext, query: OutcomeSearch) -> list[OutcomeDetail]:
        rows = await queries.list_expectations(
            db=self.db,
            bot_id=context.bot.id,
            actors=(context.memory_actor_id, PUBLIC_MEMORY_ACTOR),
            limit=query.limit,
            subject=query.subject,
            outcome_id=query.outcome_id,
        )
        if not rows:
            return []
        observations: dict[UUID, list[ObservationDetail]] = {row.id: [] for row in rows}
        for item in await queries.list_observations(db=self.db, outcome_ids=list(observations)):
            observations[item.outcome_id].append(ObservationDetail.model_validate(item, from_attributes=True))
        return [
            OutcomeDetail.model_validate(row, from_attributes=True).model_copy(
                update={"observations": observations[row.id]}
            )
            for row in rows
        ]
