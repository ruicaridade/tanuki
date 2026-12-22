import asyncio
import importlib
import importlib.util
import pkgutil

from alembic import context
from alembic.runtime.environment import NameFilterParentNames, NameFilterType
from sqlalchemy import text
from sqlalchemy.engine import Connection

import tanuki.models
import tanuki.plugins
from tanuki.lib.database import create_engine
from tanuki.lib.settings import TanukiSettings
from tanuki.models.base import TanukiBase

VERSION_TABLE = "alembic_version"

MIGRATION_LOCK_KEY = 7434001

for module in pkgutil.iter_modules(tanuki.models.__path__):
    importlib.import_module(f"tanuki.models.{module.name}")

for category in pkgutil.iter_modules(tanuki.plugins.__path__, prefix="tanuki.plugins."):
    if not category.ispkg:
        continue
    package = importlib.import_module(category.name)
    for plugin in pkgutil.iter_modules(package.__path__, prefix=f"{category.name}."):
        if plugin.ispkg and importlib.util.find_spec(f"{plugin.name}.models") is not None:
            importlib.import_module(f"{plugin.name}.models")


attributes = context.config.attributes
metadata = attributes.get("metadata", TanukiBase.metadata)
table_prefix = attributes.get("table_prefix")
version_table = attributes.get("version_table", VERSION_TABLE)
database_url = attributes.get("database_url") or TanukiSettings().database_url


def include_name(name: str | None, kind: NameFilterType, parents: NameFilterParentNames) -> bool:
    if kind != "table" or name is None:
        return True

    if table_prefix is not None:
        return name.startswith(f"{table_prefix}_")

    return not name.startswith(f"{VERSION_TABLE}_")


def run_migrations(connection: Connection) -> None:
    context.configure(
        connection=connection,
        target_metadata=metadata,
        version_table=version_table,
        include_name=include_name,
    )

    with context.begin_transaction():
        connection.execute(text("SELECT pg_advisory_xact_lock(:key)"), {"key": MIGRATION_LOCK_KEY})
        connection.execute(
            text("""
            DO $$
            BEGIN
                IF to_regclass('invocations') IS NOT NULL THEN
                    LOCK TABLE invocations IN ACCESS EXCLUSIVE MODE;
                    IF EXISTS (SELECT FROM invocations WHERE status IN ('PENDING', 'RUNNING')) THEN
                        RAISE EXCEPTION 'Drain legacy invocations before upgrading to DBOS';
                    END IF;
                END IF;
            END $$""")
        )
        context.run_migrations()


async def run_migrations_online() -> None:
    engine = create_engine(url=database_url)

    async with engine.connect() as connection:
        await connection.run_sync(run_migrations)

    await engine.dispose()


def run_migrations_offline() -> None:
    context.configure(
        url=database_url,
        target_metadata=metadata,
        version_table=version_table,
        literal_binds=True,
        dialect_opts={"paramstyle": "named"},
    )

    with context.begin_transaction():
        context.run_migrations()


if context.is_offline_mode():
    run_migrations_offline()
else:
    asyncio.run(run_migrations_online())
