from collections.abc import Sequence
from uuid import UUID

from sqlalchemy import delete, select, update
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.models.event import TurnCheckpoint


async def list_checkpoints(db: AsyncSession, request_id: UUID) -> Sequence[TurnCheckpoint]:
    result = await db.scalars(select(TurnCheckpoint).where(TurnCheckpoint.request_id == request_id))
    return result.all()


async def find_uncertain_checkpoint(db: AsyncSession, request_id: UUID) -> TurnCheckpoint | None:
    return await db.scalar(
        select(TurnCheckpoint)
        .where(TurnCheckpoint.request_id == request_id, TurnCheckpoint.result.is_(None))
        .limit(1)
    )


async def create_checkpoint(
    db: AsyncSession, request_id: UUID, step: str, result: str | None, operation_id: UUID | None = None
) -> None:
    db.add(TurnCheckpoint(request_id=request_id, step=step, result=result, operation_id=operation_id))
    await db.flush()


async def update_checkpoint(db: AsyncSession, request_id: UUID, step: str, result: str) -> None:
    await db.execute(
        update(TurnCheckpoint)
        .where(TurnCheckpoint.request_id == request_id, TurnCheckpoint.step == step)
        .values(result=result)
    )
    await db.flush()


async def delete_checkpoints(db: AsyncSession, request_id: UUID) -> None:
    await db.execute(delete(TurnCheckpoint).where(TurnCheckpoint.request_id == request_id))
    await db.flush()
