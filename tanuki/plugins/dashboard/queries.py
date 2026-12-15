from collections.abc import Sequence
from uuid import UUID

from sqlalchemy import (
    select,
)
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.models.connection import BotConnection


async def list_connections(db: AsyncSession, bot_ids: Sequence[UUID]) -> Sequence[tuple[UUID, str]]:
    result = await db.execute(
        select(BotConnection.bot_id, BotConnection.plugin)
        .where(BotConnection.bot_id.in_(bot_ids))
        .order_by(BotConnection.bot_id, BotConnection.plugin)
    )
    return result.tuples().all()
