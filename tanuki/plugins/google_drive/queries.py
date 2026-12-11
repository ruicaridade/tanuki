from collections.abc import Sequence
from datetime import datetime
from uuid import UUID

from sqlalchemy import exists, or_, select
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.models.connection import BotConnection, Connection
from tanuki.models.subscription import Subscription
from tanuki.plugins.google_drive.schema import PLUGIN_NAME


async def list_connection_ids(db: AsyncSession) -> Sequence[UUID]:
    result = await db.scalars(
        select(Connection.id).where(
            Connection.plugin == PLUGIN_NAME,
            Connection.settings["notifications"]["topic"].astext.is_not(None),
        )
    )
    return result.all()


async def list_push_connections(db: AsyncSession, subscription: str) -> Sequence[Connection]:
    result = await db.scalars(
        select(Connection).where(
            Connection.plugin == PLUGIN_NAME,
            Connection.settings["notifications"]["subscription"].astext == subscription,
        )
    )
    return result.all()


async def exists_conflicting_connection(
    db: AsyncSession, connection_id: UUID, topic: str, subscription: str
) -> bool:
    result = await db.execute(
        select(
            exists().where(
                Connection.plugin == PLUGIN_NAME,
                Connection.id != connection_id,
                or_(
                    Connection.settings["notifications"]["topic"].astext == topic,
                    Connection.settings["notifications"]["subscription"].astext == subscription,
                ),
            )
        )
    )
    return result.scalar_one()


async def find_connection(db: AsyncSession, connection_id: UUID) -> Connection | None:
    return await db.scalar(
        select(Connection).where(Connection.plugin == PLUGIN_NAME, Connection.id == connection_id)
    )


async def list_subscriptions(
    db: AsyncSession,
    connection_id: UUID,
    event_types: Sequence[str],
    now: datetime,
) -> Sequence[tuple[Subscription, BotConnection]]:
    result = await db.execute(
        select(Subscription, BotConnection)
        .join(BotConnection, BotConnection.bot_id == Subscription.bot_id)
        .where(
            BotConnection.plugin == PLUGIN_NAME,
            BotConnection.connection_id == connection_id,
            Subscription.event_type.in_(event_types),
            or_(Subscription.expires_at.is_(None), Subscription.expires_at > now),
        )
        .order_by(Subscription.created_at, Subscription.id)
    )
    return result.tuples().all()
