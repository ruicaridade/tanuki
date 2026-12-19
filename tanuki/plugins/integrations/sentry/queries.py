from collections.abc import Sequence

from sqlalchemy import select
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import joinedload

from tanuki.models.connection import BotConnection, Connection
from tanuki.plugins.integrations.sentry.schema import PLUGIN_NAME


async def list_assignments(db: AsyncSession, organization: str) -> Sequence[BotConnection]:
    return (
        await db.scalars(
            select(BotConnection)
            .join(BotConnection.connection)
            .options(joinedload(BotConnection.connection))
            .where(
                BotConnection.plugin == PLUGIN_NAME,
                Connection.settings["organization"].astext == organization,
            )
        )
    ).all()
