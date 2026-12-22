from collections.abc import Sequence
from typing import override

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.lib.engine.events import EventSink
from tanuki.models.user import User
from tanuki.proto import IdentityProtocol
from tanuki.queries import user as users
from tanuki.schema.events.user import UserCreated, UserIdentityLinked
from tanuki.schema.identity import UserDetail, VerifiedIdentity


class IdentityService(IdentityProtocol):
    def __init__(self, db: AsyncSession, events: EventSink, admin_emails: Sequence[str]) -> None:
        self.db = db
        self.events = events
        self.admins = frozenset(email.strip().lower() for email in admin_emails if email.strip())

    @override
    async def ensure_user(self, email: str) -> User:
        address = email.strip().lower()
        created = await users.create_user(db=self.db, email=address)

        if created is None:
            return await users.get_user_by_email(db=self.db, email=address)

        await self.events.emit(
            event=UserCreated(key=f"{UserCreated.type}:{created.id}", user_id=created.id, email=created.email)
        )
        return created

    @override
    async def resolve(self, identity: VerifiedIdentity) -> User:
        plugin = identity.plugin
        external_id = identity.external_id
        known = await users.find_identity(db=self.db, plugin=plugin, external_id=external_id)

        if known is not None:
            return known.user

        owner = await self.ensure_user(email=identity.email)
        await users.create_identity(
            db=self.db, plugin=plugin, external_id=external_id, user_id=owner.id, email=owner.email
        )
        linked = await users.get_identity(db=self.db, plugin=plugin, external_id=external_id)

        await self.events.emit(
            event=UserIdentityLinked(
                key=f"{UserIdentityLinked.type}:{plugin}:{external_id}",
                user_id=linked.user_id,
                plugin=plugin,
                external_id=external_id,
                email=linked.email,
            ),
        )
        return linked.user

    @override
    def is_admin(self, user: User) -> bool:
        return user.email in self.admins

    @override
    def detail(self, user: User) -> UserDetail:
        return UserDetail(id=user.id, email=user.email, admin=self.is_admin(user=user))
