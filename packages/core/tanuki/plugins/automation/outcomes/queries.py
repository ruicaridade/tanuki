from collections.abc import Sequence
from uuid import UUID

from sqlalchemy import delete, func, select
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.plugins.automation.outcomes.events import ExpectationCreated, ObservationRecorded
from tanuki.plugins.automation.outcomes.models import Expectation, Observation

OBSERVATION_LIMIT = 10


async def create_expectation(db: AsyncSession, event: ExpectationCreated) -> Expectation:
    row = Expectation(
        id=event.id,
        bot_id=event.bot_id,
        memory_actor_id=event.memory_actor_id,
        request_id=event.request_id,
        created_at=event.occurred_at,
        subject=event.draft.subject,
        expectation=event.draft.expectation,
        evaluate_after=event.draft.evaluate_after,
    )
    db.add(row)
    await db.flush()
    return row


async def create_observation(db: AsyncSession, event: ObservationRecorded) -> Observation:
    row = Observation(
        id=event.id,
        created_at=event.occurred_at,
        source=event.source,
        source_id=event.source_id,
        outcome_id=event.draft.outcome_id,
        result=event.draft.result,
        observation=event.draft.observation,
        evidence=event.draft.evidence,
    )
    db.add(row)
    await db.flush()
    return row


async def list_expectations(
    *,
    db: AsyncSession,
    bot_id: UUID,
    actors: tuple[str, ...],
    limit: int,
    subject: str | None,
    outcome_id: UUID | None,
) -> Sequence[Expectation]:
    statement = select(Expectation).where(
        Expectation.bot_id == bot_id, Expectation.memory_actor_id.in_(actors)
    )
    if subject is not None:
        statement = statement.where(Expectation.subject.icontains(subject, autoescape=True))
    if outcome_id:
        statement = statement.where(Expectation.id == outcome_id)
    return (await db.scalars(statement.order_by(Expectation.created_at.desc()).limit(limit))).all()


async def list_observations(db: AsyncSession, outcome_ids: Sequence[UUID]) -> Sequence[Observation]:
    ranked = (
        select(
            Observation.id,
            func.row_number()
            .over(
                partition_by=Observation.outcome_id,
                order_by=(Observation.created_at.desc(), Observation.id.desc()),
            )
            .label("position"),
        )
        .where(Observation.outcome_id.in_(outcome_ids))
        .subquery()
    )
    statement = (
        select(Observation)
        .join(ranked, ranked.c.id == Observation.id)
        .where(ranked.c.position <= OBSERVATION_LIMIT)
        .order_by(ranked.c.position)
    )
    return (await db.scalars(statement)).all()


async def list_reply_expectations(db: AsyncSession, bot_id: UUID, request_id: UUID) -> Sequence[UUID]:
    return (
        await db.scalars(
            select(Expectation.id).where(Expectation.bot_id == bot_id, Expectation.request_id == request_id)
        )
    ).all()


async def delete_expectations(db: AsyncSession, bot_id: UUID) -> None:
    await db.execute(delete(Expectation).where(Expectation.bot_id == bot_id))
    await db.flush()
