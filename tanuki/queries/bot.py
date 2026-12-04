from collections.abc import Sequence
from datetime import datetime

from sqlalchemy import exists, or_, select
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.models.bot import Bot
from tanuki.schema.bot import BotStatus


async def get_bot(db: AsyncSession, name: str) -> Bot:
    result = await db.execute(select(Bot).where(Bot.name == name))
    return result.scalar_one()


async def exists_bot(db: AsyncSession, name: str) -> bool:
    result = await db.execute(select(exists().where(Bot.name == name)))
    return result.scalar_one()


async def list_bots(db: AsyncSession) -> Sequence[Bot]:
    result = await db.execute(select(Bot).order_by(Bot.name))
    return result.scalars().all()


async def list_bots_by_status(db: AsyncSession, statuses: Sequence[BotStatus]) -> Sequence[Bot]:
    result = await db.execute(select(Bot).where(Bot.status.in_(statuses)).order_by(Bot.name))
    return result.scalars().all()


async def create_bot(
    db: AsyncSession,
    *,
    name: str,
    description: str,
    soul: str,
    model_id: str,
    tools: list[str],
    builtin: bool,
) -> Bot:
    bot = Bot(
        name=name,
        description=description,
        soul=soul,
        model_id=model_id,
        tools=tools,
        builtin=builtin,
        status=BotStatus.CREATING,
    )
    db.add(bot)
    await db.flush()
    await db.refresh(bot)
    return bot


async def update_bot_definition(
    db: AsyncSession,
    *,
    bot: Bot,
    name: str,
    description: str,
    soul: str,
    model_id: str,
    tools: list[str],
) -> Bot:
    bot.name = name
    bot.description = description
    bot.soul = soul
    bot.model_id = model_id
    bot.tools = tools
    await db.flush()
    await db.refresh(bot)
    return bot


async def update_bot_harness(
    db: AsyncSession,
    *,
    bot: Bot,
    status: BotStatus,
    failure_reason: str | None,
    harness_id: str | None,
    harness_arn: str | None,
    harness_version: str | None,
) -> Bot:
    bot.status = status
    bot.failure_reason = failure_reason
    bot.harness_id = harness_id
    bot.harness_arn = harness_arn
    bot.harness_version = harness_version
    await db.flush()
    await db.refresh(bot)
    return bot


async def list_bots_due_for_dream(db: AsyncSession, before: datetime) -> Sequence[Bot]:
    result = await db.execute(
        select(Bot).where(or_(Bot.dreamed_at.is_(None), Bot.dreamed_at < before)).order_by(Bot.name),
    )
    return result.scalars().all()


async def update_bot_dream(
    db: AsyncSession,
    bot: Bot,
    *,
    instructions: str | None,
    dreamed_at: datetime,
) -> Bot:
    bot.instructions = instructions
    bot.dreamed_at = dreamed_at
    await db.flush()
    await db.refresh(bot)
    return bot


async def delete_bot(db: AsyncSession, bot: Bot) -> None:
    await db.delete(bot)
    await db.flush()
