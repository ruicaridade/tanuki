from collections.abc import Sequence
from uuid import UUID

from sqlalchemy import exists, select
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import joinedload

from tanuki.models.access import BotGrant
from tanuki.models.user import User
from tanuki.schema.access import BotAccessLevel

GRANT_RELATIONS = (joinedload(BotGrant.user), joinedload(BotGrant.granter))


async def find_bot_grant(db: AsyncSession, bot_id: UUID, user_id: UUID) -> BotGrant | None:
    result = await db.execute(
        select(BotGrant)
        .options(*GRANT_RELATIONS)
        .where(BotGrant.bot_id == bot_id, BotGrant.user_id == user_id),
    )
    return result.scalar_one_or_none()


async def exists_bot_grant(db: AsyncSession, bot_id: UUID, user_id: UUID) -> bool:
    result = await db.execute(select(exists().where(BotGrant.bot_id == bot_id, BotGrant.user_id == user_id)))
    return result.scalar_one()


async def list_bot_grants(db: AsyncSession, bot_id: UUID) -> Sequence[BotGrant]:
    result = await db.execute(
        select(BotGrant)
        .options(*GRANT_RELATIONS)
        .where(BotGrant.bot_id == bot_id)
        .order_by(BotGrant.created_at),
    )
    return result.scalars().all()


async def list_bot_owner_emails(db: AsyncSession, bot_id: UUID) -> Sequence[str]:
    result = await db.execute(
        select(User.email)
        .join(BotGrant, BotGrant.user_id == User.id)
        .where(BotGrant.bot_id == bot_id, BotGrant.level == BotAccessLevel.OWNER)
        .order_by(User.email),
    )
    return result.scalars().all()


async def list_bot_levels(db: AsyncSession, user_id: UUID) -> Sequence[tuple[UUID, BotAccessLevel]]:
    result = await db.execute(select(BotGrant.bot_id, BotGrant.level).where(BotGrant.user_id == user_id))
    return result.tuples().all()


async def create_bot_grant(
    db: AsyncSession, *, bot_id: UUID, user_id: UUID, level: BotAccessLevel, granted_by: UUID | None
) -> BotGrant:
    grant = BotGrant(bot_id=bot_id, user_id=user_id, level=level, granted_by=granted_by)
    db.add(grant)
    await db.flush()
    await db.refresh(grant)
    return grant


async def update_bot_grant(
    db: AsyncSession, grant: BotGrant, level: BotAccessLevel, granted_by: UUID | None
) -> BotGrant:
    grant.level = level
    grant.granted_by = granted_by
    await db.flush()
    await db.refresh(grant)
    return grant


async def delete_bot_grant(db: AsyncSession, grant: BotGrant) -> None:
    await db.delete(grant)
    await db.flush()
