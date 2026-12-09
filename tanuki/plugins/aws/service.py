from uuid import UUID

from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.models.bot import Bot
from tanuki.plugins.aws import queries
from tanuki.plugins.aws.errors import BotRoleNotFoundError
from tanuki.plugins.aws.events import AwsRoleAssigned, AwsRoleRemoved
from tanuki.plugins.aws.models import BotRole
from tanuki.plugins.aws.schema import BotRoleDetail, BotRoleUpdate
from tanuki.services.events import EventSink


class BotRoleService:
    def __init__(self, db: AsyncSession, events: EventSink) -> None:
        self.db = db
        self.events = events

    async def get_role(self, bot: Bot) -> BotRoleDetail:
        return _detail(bot=bot, role=await self._role(bot=bot))

    async def find_role(self, bot: Bot) -> BotRole | None:
        if not await queries.exists_bot_role(db=self.db, bot_id=bot.id):
            return None

        return await queries.get_bot_role(db=self.db, bot_id=bot.id)

    async def assign_role(self, bot: Bot, assignment: BotRoleUpdate, assigned_by: UUID) -> BotRoleDetail:
        held = await self.find_role(bot=bot)
        role = (
            await queries.create_bot_role(
                db=self.db, bot_id=bot.id, role_arn=assignment.role_arn, assigned_by=assigned_by
            )
            if held is None
            else await queries.update_bot_role(
                db=self.db, role=held, role_arn=assignment.role_arn, assigned_by=assigned_by
            )
        )

        await self.events.emit(
            event=AwsRoleAssigned(bot_id=bot.id, role_arn=role.role_arn, assigned_by=assigned_by)
        )
        return _detail(bot=bot, role=role)

    async def remove_role(self, bot: Bot, removed_by: UUID) -> None:
        role = await self._role(bot=bot)
        role_arn = role.role_arn

        await queries.delete_bot_role(db=self.db, role=role)

        await self.events.emit(event=AwsRoleRemoved(bot_id=bot.id, role_arn=role_arn, removed_by=removed_by))

    async def _role(self, bot: Bot) -> BotRole:
        role = await self.find_role(bot=bot)

        if role is None:
            raise BotRoleNotFoundError(bot=bot.name)

        return role


def _detail(bot: Bot, role: BotRole) -> BotRoleDetail:
    return BotRoleDetail(
        bot=bot.name,
        role_arn=role.role_arn,
        assigned_by=role.assigned_by,
        updated_at=role.updated_at,
    )
