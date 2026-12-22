from alembic.runtime.migration import MigrationContext
from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import Session


async def ping(db: AsyncSession) -> None:
    await db.execute(select(1))


async def list_applied_migrations(db: AsyncSession, version_table: str) -> frozenset[str]:
    return await db.run_sync(_read_applied_migrations, version_table)


def _read_applied_migrations(session: Session, version_table: str) -> frozenset[str]:
    context = MigrationContext.configure(
        connection=session.connection(), opts={"version_table": version_table}
    )
    return frozenset(context.get_current_heads())
