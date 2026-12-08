from collections.abc import Sequence
from uuid import UUID

from sqlalchemy import exists, select
from sqlalchemy.ext.asyncio import AsyncSession

from tanuki.models.bot import Bot
from tanuki.schema.avatar import BotAvatar
from tanuki.schema.bot import BotConfig, BotStatus


async def get_bot(db: AsyncSession, name: str) -> Bot:
    result = await db.execute(select(Bot).where(Bot.name == name))
    return result.scalar_one()


async def get_bot_by_id(db: AsyncSession, bot_id: UUID) -> Bot:
    result = await db.execute(select(Bot).where(Bot.id == bot_id))
    return result.scalar_one()


async def exists_bot_id(db: AsyncSession, bot_id: UUID) -> bool:
    result = await db.execute(select(exists().where(Bot.id == bot_id)))
    return result.scalar_one()


async def exists_bot(db: AsyncSession, name: str) -> bool:
    result = await db.execute(select(exists().where(Bot.name == name)))
    return result.scalar_one()


async def list_bots(db: AsyncSession) -> Sequence[Bot]:
    result = await db.execute(select(Bot).order_by(Bot.name))
    return result.scalars().all()


async def create_bot(
    db: AsyncSession,
    *,
    name: str,
    display_name: str,
    description: str,
    soul: str,
    model_id: str,
    tools: list[str],
    config: BotConfig,
    avatar: BotAvatar,
    builtin: bool,
) -> Bot:
    bot = Bot(
        name=name,
        display_name=display_name,
        description=description,
        soul=soul,
        model_id=model_id,
        tools=tools,
        config=config,
        avatar=avatar,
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
    display_name: str,
    description: str,
    soul: str,
    model_id: str,
    tools: list[str],
    config: BotConfig,
    avatar: BotAvatar,
) -> Bot:
    bot.name = name
    bot.display_name = display_name
    bot.description = description
    bot.soul = soul
    bot.model_id = model_id
    bot.tools = tools
    bot.config = config
    bot.avatar = avatar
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
) -> Bot:
    bot.status = status
    bot.failure_reason = failure_reason
    bot.harness_id = harness_id
    bot.harness_arn = harness_arn
    await db.flush()
    await db.refresh(bot)
    return bot


async def update_bot_memory(db: AsyncSession, *, bot: Bot, memory_id: str, memory_arn: str) -> Bot:
    bot.memory_id = memory_id
    bot.memory_arn = memory_arn
    await db.flush()
    await db.refresh(bot)
    return bot


async def delete_bot(db: AsyncSession, bot: Bot) -> None:
    await db.delete(bot)
    await db.flush()
