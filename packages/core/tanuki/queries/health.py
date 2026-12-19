from alembic.runtime.migration import MigrationContext
from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import Session


async def ping(db: AsyncSession) -> None:
    await db.execute(select(1))


async def list_applied_migrations(db: AsyncSession) -> frozenset[str]:
    return await db.run_sync(_read_applied_migrations)


def _read_applied_migrations(session: Session) -> frozenset[str]:
    context = MigrationContext.configure(connection=session.connection())
    return frozenset(context.get_current_heads())
