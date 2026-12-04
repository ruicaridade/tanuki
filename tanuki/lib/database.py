from collections.abc import AsyncIterator
from typing import Annotated, TypedDict, cast

from fastapi import Depends, Request
from sqlalchemy import event
from sqlalchemy.engine.interfaces import DBAPIConnection
from sqlalchemy.ext.asyncio import AsyncEngine, AsyncSession, async_sessionmaker, create_async_engine
from sqlalchemy.pool import ConnectionPoolEntry

NAMING_CONVENTION = {
    "ix": "ix_%(column_0_label)s",
    "uq": "uq_%(table_name)s_%(column_0_name)s",
    "ck": "ck_%(table_name)s_%(constraint_name)s",
    "fk": "fk_%(table_name)s_%(column_0_name)s_%(referred_table_name)s",
    "pk": "pk_%(table_name)s",
}


class DatabaseState(TypedDict):
    session_factory: async_sessionmaker[AsyncSession]
    migration_heads: frozenset[str]


def create_engine(url: str) -> AsyncEngine:
    engine = create_async_engine(url)

    if engine.dialect.name == "sqlite":
        event.listen(engine.sync_engine, "connect", _configure_sqlite)

    return engine


def create_session_factory(engine: AsyncEngine) -> async_sessionmaker[AsyncSession]:
    return async_sessionmaker(engine, expire_on_commit=False)


def get_database_state(request: Request) -> DatabaseState:
    return cast(DatabaseState, request.scope["state"])


CurrentDatabaseState = Annotated[DatabaseState, Depends(get_database_state)]


async def get_session(state: CurrentDatabaseState) -> AsyncIterator[AsyncSession]:
    async with state["session_factory"]() as session:
        yield session


Database = Annotated[AsyncSession, Depends(get_session)]


def _configure_sqlite(connection: DBAPIConnection, _record: ConnectionPoolEntry) -> None:
    cursor = connection.cursor()
    cursor.execute("PRAGMA foreign_keys = ON")
    cursor.execute("PRAGMA journal_mode = WAL")
    cursor.close()
