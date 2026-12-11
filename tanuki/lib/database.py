from collections.abc import AsyncIterator
from typing import Annotated, TypedDict, cast

from fastapi import Depends, Request
from sqlalchemy.ext.asyncio import AsyncEngine, AsyncSession, async_sessionmaker, create_async_engine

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


def create_engine(url: str, pool_size: int = 5) -> AsyncEngine:
    return create_async_engine(url, pool_pre_ping=True, pool_size=pool_size)


def create_session_factory(engine: AsyncEngine) -> async_sessionmaker[AsyncSession]:
    return async_sessionmaker(engine, expire_on_commit=False)


def get_database_state(request: Request) -> DatabaseState:
    return cast(DatabaseState, request.scope["state"])


CurrentDatabaseState = Annotated[DatabaseState, Depends(get_database_state)]


async def get_session(state: CurrentDatabaseState) -> AsyncIterator[AsyncSession]:
    async with state["session_factory"]() as session:
        yield session


Database = Annotated[AsyncSession, Depends(get_session)]
