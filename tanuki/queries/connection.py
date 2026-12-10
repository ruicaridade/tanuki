from collections.abc import Sequence
from uuid import UUID

from pydantic import JsonValue
from sqlalchemy import exists, select
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import joinedload

from tanuki.models.bot import Bot
from tanuki.models.connection import BotConnection, Connection


async def get_connection(db: AsyncSession, plugin: str, name: str) -> Connection:
    result = await db.execute(select(Connection).where(Connection.plugin == plugin, Connection.name == name))
    return result.scalar_one()


async def exists_connection(db: AsyncSession, plugin: str, name: str) -> bool:
    result = await db.execute(select(exists().where(Connection.plugin == plugin, Connection.name == name)))
    return result.scalar_one()


async def list_connections(db: AsyncSession) -> Sequence[Connection]:
    result = await db.execute(select(Connection).order_by(Connection.plugin, Connection.name))
    return result.scalars().all()


async def list_connected_bot_names(db: AsyncSession, connection_id: UUID) -> Sequence[str]:
    result = await db.execute(
        select(Bot.name)
        .join(BotConnection, BotConnection.bot_id == Bot.id)
        .where(BotConnection.connection_id == connection_id)
        .order_by(Bot.name),
    )
    return result.scalars().all()


async def create_connection(
    db: AsyncSession,
    *,
    plugin: str,
    name: str,
    credential: str,
    settings: dict[str, JsonValue],
    created_by: UUID | None,
) -> Connection:
    connection = Connection(
        plugin=plugin, name=name, credential=credential, settings=settings, created_by=created_by
    )
    db.add(connection)
    await db.flush()
    await db.refresh(connection)
    return connection


async def update_connection(
    db: AsyncSession, connection: Connection, credential: str, settings: dict[str, JsonValue]
) -> Connection:
    connection.credential = credential
    connection.settings = settings
    await db.flush()
    await db.refresh(connection)
    return connection


async def delete_connection(db: AsyncSession, connection: Connection) -> None:
    await db.delete(connection)
    await db.flush()


async def get_bot_connection(db: AsyncSession, bot_id: UUID, plugin: str) -> BotConnection:
    result = await db.execute(
        select(BotConnection)
        .options(joinedload(BotConnection.connection))
        .where(BotConnection.bot_id == bot_id, BotConnection.plugin == plugin),
    )
    return result.scalar_one()


async def exists_bot_connection(db: AsyncSession, bot_id: UUID, plugin: str) -> bool:
    result = await db.execute(
        select(exists().where(BotConnection.bot_id == bot_id, BotConnection.plugin == plugin))
    )
    return result.scalar_one()


async def list_bot_connections(db: AsyncSession, bot_id: UUID) -> Sequence[BotConnection]:
    result = await db.execute(
        select(BotConnection)
        .options(joinedload(BotConnection.connection))
        .where(BotConnection.bot_id == bot_id)
        .order_by(BotConnection.plugin),
    )
    return result.scalars().all()


async def create_bot_connection(
    db: AsyncSession,
    *,
    bot_id: UUID,
    connection: Connection,
    settings: dict[str, JsonValue],
    assigned_by: UUID | None,
) -> BotConnection:
    assignment = BotConnection(
        bot_id=bot_id,
        connection_id=connection.id,
        plugin=connection.plugin,
        settings=settings,
        assigned_by=assigned_by,
    )
    db.add(assignment)
    await db.flush()
    return await get_bot_connection(db=db, bot_id=bot_id, plugin=connection.plugin)


async def update_bot_connection(
    db: AsyncSession,
    assignment: BotConnection,
    connection: Connection,
    settings: dict[str, JsonValue],
    assigned_by: UUID | None,
) -> BotConnection:
    bot_id = assignment.bot_id
    assignment.connection_id = connection.id
    assignment.settings = settings
    assignment.assigned_by = assigned_by
    await db.flush()
    db.expire(assignment)
    return await get_bot_connection(db=db, bot_id=bot_id, plugin=connection.plugin)


async def delete_bot_connection(db: AsyncSession, assignment: BotConnection) -> None:
    await db.delete(assignment)
    await db.flush()
