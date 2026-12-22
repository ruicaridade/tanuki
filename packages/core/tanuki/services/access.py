from collections.abc import Sequence
from typing import override
from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.errors.access import BotAccessDeniedError, BotGrantLastOwnerError, BotGrantNotFoundError
from tanuki.lib.builtins import builtin_open_level
from tanuki.lib.engine.events import EventSink
from tanuki.models.access import BotGrant
from tanuki.models.bot import Bot
from tanuki.models.user import User
from tanuki.proto import BotAccessProtocol, IdentityProtocol
from tanuki.queries import access as grants
from tanuki.queries import user as users
from tanuki.schema.access import BotAccessLevel, BotGrantListItem
from tanuki.schema.events.bot import BotAccessGranted, BotAccessRevoked


class BotAccessService(BotAccessProtocol):
    def __init__(self, db: AsyncSession, events: EventSink, identities: IdentityProtocol) -> None:
        self.db = db
        self.events = events
        self.identities = identities

    @override
    async def level(self, bot: Bot, user_id: UUID | None) -> BotAccessLevel | None:
        person = await self._find_user(user_id=user_id)

        if person is None:
            return None

        if self.identities.is_admin(user=person):
            return BotAccessLevel.OWNER

        granted = await self._find_level(bot=bot, user_id=person.id)
        return _effective_level(bot=bot, granted=granted)

    @override
    async def allows(self, bot: Bot, user_id: UUID | None, level: BotAccessLevel) -> bool:
        held = await self.level(bot=bot, user_id=user_id)
        return held is not None and held.rank >= level.rank

    @override
    async def require(self, bot: Bot, user_id: UUID | None, level: BotAccessLevel) -> None:
        held = await self.level(bot=bot, user_id=user_id)

        if held is not None and held.rank >= level.rank:
            return

        person = await self._find_user(user_id=user_id)

        raise BotAccessDeniedError(
            bot=bot.name,
            email=None if person is None else person.email,
            held=held,
            needed=level,
            owners=await self.owner_emails(bot=bot),
        )

    @override
    async def owner_emails(self, bot: Bot) -> list[str]:
        return list(await grants.list_bot_owner_emails(db=self.db, bot_id=bot.id))

    @override
    async def accessible(self, bots: Sequence[Bot], user_id: UUID | None) -> list[Bot]:
        levels = await self.levels(bots=bots, user_id=user_id)
        return [bot for bot in bots if bot.id in levels]

    @override
    async def levels(self, bots: Sequence[Bot], user_id: UUID | None) -> dict[UUID, BotAccessLevel]:
        person = await self._find_user(user_id=user_id)
        if person is None:
            return {}

        if self.identities.is_admin(user=person):
            return {bot.id: BotAccessLevel.OWNER for bot in bots}

        grants_by_bot = dict(await grants.list_bot_levels(db=self.db, user_id=person.id))
        return {
            bot.id: level
            for bot in bots
            if (level := _effective_level(bot=bot, granted=grants_by_bot.get(bot.id))) is not None
        }

    @override
    async def list_grants(self, bot: Bot) -> list[BotGrantListItem]:
        found = await grants.list_bot_grants(db=self.db, bot_id=bot.id)
        return [
            BotGrantListItem(
                email=grant.user.email,
                level=grant.level,
                granted_by=None if grant.granter is None else grant.granter.email,
                created_at=grant.created_at,
            )
            for grant in found
        ]

    @override
    async def grant(self, bot: Bot, email: str, level: BotAccessLevel, granted_by: UUID | None) -> BotGrant:
        person = await self.identities.ensure_user(email=email)

        held = await grants.find_bot_grant(db=self.db, bot_id=bot.id, user_id=person.id)

        if held is None:
            created = await grants.create_bot_grant(
                db=self.db, bot_id=bot.id, user_id=person.id, level=level, granted_by=granted_by
            )
            await self._granted(bot=bot, person=person, level=level, previous=None, granted_by=granted_by)
            return created

        previous = held.level

        if previous is BotAccessLevel.OWNER and level is not BotAccessLevel.OWNER:
            await self._require_other_owner(bot=bot, email=person.email)

        updated = await grants.update_bot_grant(db=self.db, grant=held, level=level, granted_by=granted_by)

        if previous is not level:
            await self._granted(bot=bot, person=person, level=level, previous=previous, granted_by=granted_by)

        return updated

    @override
    async def grant_owner(self, bot: Bot, user_id: UUID) -> None:
        if await grants.exists_bot_grant(db=self.db, bot_id=bot.id, user_id=user_id):
            return

        await grants.create_bot_grant(
            db=self.db,
            bot_id=bot.id,
            user_id=user_id,
            level=BotAccessLevel.OWNER,
            granted_by=user_id,
        )
        person = await users.get_user(db=self.db, user_id=user_id)
        await self._granted(
            bot=bot, person=person, level=BotAccessLevel.OWNER, previous=None, granted_by=user_id
        )

    @override
    async def revoke(self, bot: Bot, email: str, revoked_by: UUID | None) -> None:
        address = email.strip().lower()

        person = await users.find_user_by_email(db=self.db, email=address)

        if person is None:
            raise BotGrantNotFoundError(bot=bot.name, email=address)

        held = await grants.find_bot_grant(db=self.db, bot_id=bot.id, user_id=person.id)

        if held is None:
            raise BotGrantNotFoundError(bot=bot.name, email=address)

        level = held.level

        if level is BotAccessLevel.OWNER:
            await self._require_other_owner(bot=bot, email=address)

        await grants.delete_bot_grant(db=self.db, grant=held)
        await self.events.emit(
            event=BotAccessRevoked(
                bot_id=bot.id, user_id=person.id, email=person.email, level=level, revoked_by=revoked_by
            ),
        )

    async def _granted(
        self,
        *,
        bot: Bot,
        person: User,
        level: BotAccessLevel,
        previous: BotAccessLevel | None,
        granted_by: UUID | None,
    ) -> None:
        await self.events.emit(
            event=BotAccessGranted(
                bot_id=bot.id,
                user_id=person.id,
                email=person.email,
                level=level,
                previous_level=previous,
                granted_by=granted_by,
            ),
        )

    async def _require_other_owner(self, bot: Bot, email: str) -> None:
        owners = await self.owner_emails(bot=bot)

        if [owner for owner in owners if owner != email]:
            return

        raise BotGrantLastOwnerError(bot=bot.name, email=email)

    async def _find_user(self, user_id: UUID | None) -> User | None:
        return None if user_id is None else await users.find_user(db=self.db, user_id=user_id)

    async def _find_level(self, bot: Bot, user_id: UUID) -> BotAccessLevel | None:
        held = await grants.find_bot_grant(db=self.db, bot_id=bot.id, user_id=user_id)
        return None if held is None else held.level


def _effective_level(bot: Bot, granted: BotAccessLevel | None) -> BotAccessLevel | None:
    public = builtin_open_level(bot=bot)
    if granted is None or public is None:
        return granted or public

    return max(granted, public, key=lambda level: level.rank)
