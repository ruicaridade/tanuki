from uuid import UUID

from sqlalchemy import exists, select
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.plugins.aws.models import BotRole


async def exists_bot_role(db: AsyncSession, bot_id: UUID) -> bool:
    result = await db.execute(select(exists().where(BotRole.bot_id == bot_id)))
    return result.scalar_one()


async def get_bot_role(db: AsyncSession, bot_id: UUID) -> BotRole:
    result = await db.execute(select(BotRole).where(BotRole.bot_id == bot_id))
    return result.scalar_one()


async def create_bot_role(db: AsyncSession, *, bot_id: UUID, role_arn: str, assigned_by: UUID) -> BotRole:
    role = BotRole(bot_id=bot_id, role_arn=role_arn, assigned_by=assigned_by)
    db.add(role)
    await db.flush()
    await db.refresh(role)
    return role


async def update_bot_role(db: AsyncSession, role: BotRole, role_arn: str, assigned_by: UUID) -> BotRole:
    role.role_arn = role_arn
    role.assigned_by = assigned_by
    await db.flush()
    await db.refresh(role)
    return role


async def delete_bot_role(db: AsyncSession, role: BotRole) -> None:
    await db.delete(role)
    await db.flush()
