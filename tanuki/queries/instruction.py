from collections.abc import Sequence
from datetime import datetime
from uuid import UUID

from sqlalchemy import exists, select
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.models.bot import Bot
from tanuki.models.instruction import Instruction
from tanuki.schema.instruction import InstructionUrgency


async def get_instruction(db: AsyncSession, bot: Bot, instruction_id: UUID) -> Instruction:
    result = await db.execute(
        select(Instruction).where(Instruction.bot_id == bot.id, Instruction.id == instruction_id),
    )
    return result.scalar_one()


async def exists_instruction(db: AsyncSession, bot: Bot, instruction_id: UUID) -> bool:
    result = await db.execute(
        select(exists().where(Instruction.bot_id == bot.id, Instruction.id == instruction_id)),
    )
    return result.scalar_one()


async def list_instructions(db: AsyncSession, bot: Bot) -> Sequence[Instruction]:
    result = await db.execute(
        select(Instruction).where(Instruction.bot_id == bot.id).order_by(Instruction.created_at.desc()),
    )
    return result.scalars().all()


async def list_active_instructions(db: AsyncSession, bot: Bot, until: datetime) -> Sequence[Instruction]:
    result = await db.execute(
        select(Instruction)
        .where(
            Instruction.bot_id == bot.id,
            Instruction.revoked_at.is_(None),
            Instruction.created_at <= until,
        )
        .order_by(Instruction.created_at),
    )
    return result.scalars().all()


async def list_undreamt_instructions(db: AsyncSession, bot: Bot, until: datetime) -> Sequence[Instruction]:
    statement = select(Instruction).where(
        Instruction.bot_id == bot.id,
        Instruction.revoked_at.is_(None),
        Instruction.created_at <= until,
    )

    if bot.dreamed_at is not None:
        statement = statement.where(Instruction.created_at > bot.dreamed_at)

    result = await db.execute(statement.order_by(Instruction.created_at))
    return result.scalars().all()


async def list_withdrawn_instructions(db: AsyncSession, bot: Bot) -> Sequence[Instruction]:
    if bot.dreamed_at is None:
        return ()

    result = await db.execute(
        select(Instruction)
        .where(
            Instruction.bot_id == bot.id,
            Instruction.created_at <= bot.dreamed_at,
            Instruction.revoked_at > bot.dreamed_at,
        )
        .order_by(Instruction.created_at),
    )
    return result.scalars().all()


async def create_instruction(
    db: AsyncSession,
    bot: Bot,
    *,
    summary: str,
    urgency: InstructionUrgency,
    session_id: str,
) -> Instruction:
    instruction = Instruction(bot_id=bot.id, summary=summary, urgency=urgency, session_id=session_id)
    db.add(instruction)
    await db.flush()
    await db.refresh(instruction)
    return instruction


async def update_instruction_revoked(
    db: AsyncSession, instruction: Instruction, revoked_at: datetime
) -> Instruction:
    instruction.revoked_at = revoked_at
    await db.flush()
    await db.refresh(instruction)
    return instruction
