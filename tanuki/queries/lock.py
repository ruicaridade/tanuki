from sqlalchemy import func, select
from sqlalchemy.ext.asyncio import AsyncSession


async def create_transaction_lock(db: AsyncSession, key: int) -> None:
    await db.execute(select(func.pg_advisory_xact_lock(key)))
