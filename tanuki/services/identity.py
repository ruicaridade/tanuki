from collections.abc import Sequence

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.models.user import User
from tanuki.queries import user as users
from tanuki.schema.identity import UserDetail, VerifiedIdentity


class IdentityService:
    def __init__(self, db: AsyncSession, admin_emails: Sequence[str]) -> None:
        self.db = db
        self.admins = frozenset(email.strip().lower() for email in admin_emails if email.strip())

    async def resolve(self, identity: VerifiedIdentity) -> User:
        return await self.link(plugin=identity.plugin, external_id=identity.external_id, email=identity.email)

    async def link(self, plugin: str, external_id: str, email: str) -> User:
        if await users.exists_identity(db=self.db, plugin=plugin, external_id=external_id):
            known = await users.get_identity(db=self.db, plugin=plugin, external_id=external_id)
            return known.user

        address = email.strip().lower()

        await users.create_user(db=self.db, email=address)
        owner = await users.get_user_by_email(db=self.db, email=address)
        await users.create_identity(
            db=self.db, plugin=plugin, external_id=external_id, user_id=owner.id, email=address
        )

        linked = await users.get_identity(db=self.db, plugin=plugin, external_id=external_id)
        return linked.user

    def is_admin(self, user: User) -> bool:
        return user.email in self.admins

    def detail(self, user: User) -> UserDetail:
        return UserDetail(id=user.id, email=user.email, admin=self.is_admin(user=user))
