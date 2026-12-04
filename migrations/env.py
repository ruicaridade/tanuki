import asyncio
import importlib
import pkgutil

from alembic import context
from sqlalchemy.engine import Connection

import tanuki.models
from tanuki.lib.database import create_engine
from tanuki.lib.settings import TanukiSettings
from tanuki.models.base import TanukiBase

for module in pkgutil.iter_modules(tanuki.models.__path__):
    importlib.import_module(f"tanuki.models.{module.name}")


def run_migrations(connection: Connection) -> None:
    context.configure(connection=connection, target_metadata=TanukiBase.metadata, render_as_batch=True)

    with context.begin_transaction():
        context.run_migrations()


async def run_migrations_online() -> None:
    engine = create_engine(url=TanukiSettings().database_url)

    async with engine.connect() as connection:
        await connection.run_sync(run_migrations)

    await engine.dispose()


def run_migrations_offline() -> None:
    context.configure(
        url=TanukiSettings().database_url,
        target_metadata=TanukiBase.metadata,
        render_as_batch=True,
        literal_binds=True,
        dialect_opts={"paramstyle": "named"},
    )

    with context.begin_transaction():
        context.run_migrations()


if context.is_offline_mode():
    run_migrations_offline()
else:
    asyncio.run(run_migrations_online())
