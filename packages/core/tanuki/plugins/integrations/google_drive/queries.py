from collections.abc import Sequence
from datetime import datetime
from uuid import UUID

from pydantic import JsonValue
from sqlalchemy import delete, exists, or_, select
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.models.connection import BotConnection, Connection
from tanuki.models.subscription import Subscription
from tanuki.plugins.integrations.google_drive.models import GoogleDriveSnapshot
from tanuki.plugins.integrations.google_drive.schema import PLUGIN_NAME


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


async def list_poll_connection_ids(
    db: AsyncSession, event_types: Sequence[str], now: datetime
) -> Sequence[UUID]:
    active = (
        select(Connection.id)
        .join(BotConnection, BotConnection.connection_id == Connection.id)
        .join(Subscription, Subscription.bot_id == BotConnection.bot_id)
        .where(
            Connection.plugin == PLUGIN_NAME,
            Connection.settings["notifications"]["topic"].astext.is_(None),
            Subscription.event_type.in_(event_types),
            or_(Subscription.expires_at.is_(None), Subscription.expires_at > now),
        )
    )
    result = await db.scalars(active.union(select(GoogleDriveSnapshot.connection_id)))
    return result.all()


async def list_snapshots(db: AsyncSession, connection_id: UUID) -> Sequence[GoogleDriveSnapshot]:
    result = await db.scalars(
        select(GoogleDriveSnapshot).where(GoogleDriveSnapshot.connection_id == connection_id)
    )
    return result.all()


async def list_poll_times(db: AsyncSession, connection_id: UUID) -> dict[UUID, datetime]:
    result = await db.execute(
        select(GoogleDriveSnapshot.subscription_ids, GoogleDriveSnapshot.checked_at).where(
            GoogleDriveSnapshot.connection_id == connection_id
        )
    )
    return {
        identifier: checked_at for identifiers, checked_at in result.tuples() for identifier in identifiers
    }


async def update_snapshot(
    db: AsyncSession,
    snapshot: GoogleDriveSnapshot,
    checked_at: datetime,
    subscription_ids: list[UUID],
    files: dict[str, JsonValue],
) -> None:
    snapshot.checked_at = checked_at
    snapshot.subscription_ids = subscription_ids
    snapshot.files = files
    db.add(snapshot)
    await db.flush()


async def delete_snapshots(db: AsyncSession, connection_id: UUID, keep: Sequence[str] = ()) -> None:
    await db.execute(
        delete(GoogleDriveSnapshot).where(
            GoogleDriveSnapshot.connection_id == connection_id,
            GoogleDriveSnapshot.target_id.not_in(keep),
        )
    )
    await db.flush()
