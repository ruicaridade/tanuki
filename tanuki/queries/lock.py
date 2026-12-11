from uuid import UUID

from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.models.bot import Bot


async def create_bot_lock(db: AsyncSession, bot_id: UUID) -> bool:
    result = await db.execute(select(Bot.id).where(Bot.id == bot_id).with_for_update(key_share=True))
    return result.scalar_one_or_none() is not None
