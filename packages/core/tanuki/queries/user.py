from uuid import UUID

from sqlalchemy import select
from sqlalchemy.dialects.postgresql import insert
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import joinedload

from tanuki.models.user import Identity, User


async def get_user(db: AsyncSession, user_id: UUID) -> User:
    result = await db.execute(select(User).where(User.id == user_id))
    return result.scalar_one()


async def get_user_by_email(db: AsyncSession, email: str) -> User:
    result = await db.execute(select(User).where(User.email == email))
    return result.scalar_one()


async def find_user(db: AsyncSession, user_id: UUID) -> User | None:
    return await db.get(User, user_id)


async def find_user_by_email(db: AsyncSession, email: str) -> User | None:
    return await db.scalar(select(User).where(User.email == email))


async def create_user(db: AsyncSession, email: str) -> User | None:
    statement = (
        insert(User).values(email=email).on_conflict_do_nothing(index_elements=[User.email]).returning(User)
    )
    person = await db.scalar(statement)
    await db.flush()
    return person


async def get_identity(db: AsyncSession, plugin: str, external_id: str) -> Identity:
    result = await db.execute(
        select(Identity)
        .options(joinedload(Identity.user))
        .where(Identity.plugin == plugin, Identity.external_id == external_id),
    )
    return result.scalar_one()


async def find_identity(db: AsyncSession, plugin: str, external_id: str) -> Identity | None:
    result = await db.execute(
        select(Identity)
        .options(joinedload(Identity.user))
        .where(Identity.plugin == plugin, Identity.external_id == external_id),
    )
    return result.scalar_one_or_none()


async def create_identity(
    db: AsyncSession, *, plugin: str, external_id: str, user_id: UUID, email: str
) -> None:
    statement = (
        insert(Identity)
        .values(plugin=plugin, external_id=external_id, user_id=user_id, email=email)
        .on_conflict_do_nothing(index_elements=[Identity.plugin, Identity.external_id])
    )
    await db.execute(statement)
    await db.flush()
