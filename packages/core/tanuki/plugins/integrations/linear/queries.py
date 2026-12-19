from collections.abc import Sequence
from uuid import UUID

from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.models.connection import Connection
from tanuki.plugins.integrations.linear.schema import PLUGIN_NAME


async def list_connection_names_by_client_id(
    db: AsyncSession, client_id: str, excluding: UUID
) -> Sequence[str]:
    result = await db.execute(
        select(Connection.name)
        .where(
            Connection.plugin == PLUGIN_NAME,
            Connection.settings["client_id"].astext == client_id,
            Connection.id != excluding,
        )
        .order_by(Connection.name)
    )
    return result.scalars().all()
