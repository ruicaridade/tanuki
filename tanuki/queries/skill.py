from collections.abc import Sequence
from uuid import UUID

from sqlalchemy import delete, exists, select
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import joinedload

from tanuki.lib.clock import utc_now
from tanuki.models.skill import BotSkill, BotSkillFile


async def list_skills(db: AsyncSession, bot_id: UUID) -> Sequence[BotSkill]:
    result = await db.execute(
        select(BotSkill)
        .where(BotSkill.bot_id == bot_id)
        .options(joinedload(BotSkill.files).defer(BotSkillFile.content, raiseload=True))
        .order_by(BotSkill.name)
        .execution_options(populate_existing=True)
    )
    return result.unique().scalars().all()


async def list_skills_with_content(db: AsyncSession, bot_id: UUID) -> Sequence[BotSkill]:
    result = await db.execute(
        select(BotSkill)
        .where(BotSkill.bot_id == bot_id)
        .options(joinedload(BotSkill.files))
        .order_by(BotSkill.name)
        .execution_options(populate_existing=True)
    )
    return result.unique().scalars().all()


async def exists_skill(db: AsyncSession, bot_id: UUID, name: str) -> bool:
    result = await db.execute(select(exists().where(BotSkill.bot_id == bot_id, BotSkill.name == name)))
    return result.scalar_one()


async def get_skill(db: AsyncSession, bot_id: UUID, name: str) -> BotSkill:
    result = await db.execute(
        select(BotSkill)
        .where(BotSkill.bot_id == bot_id, BotSkill.name == name)
        .options(joinedload(BotSkill.files).defer(BotSkillFile.content, raiseload=True))
        .execution_options(populate_existing=True)
    )
    return result.unique().scalar_one()


async def create_skill(
    db: AsyncSession, *, bot_id: UUID, name: str, description: str, updated_by: UUID | None
) -> BotSkill:
    skill = BotSkill(bot_id=bot_id, name=name, description=description, updated_by=updated_by)
    db.add(skill)
    await db.flush()
    return skill


async def update_skill(
    db: AsyncSession, *, skill: BotSkill, description: str, updated_by: UUID | None
) -> BotSkill:
    skill.description = description
    skill.updated_by = updated_by
    skill.updated_at = utc_now()
    await db.flush()
    return skill


async def delete_skill(db: AsyncSession, skill: BotSkill) -> None:
    await db.delete(skill)
    await db.flush()


async def exists_skill_file(db: AsyncSession, skill_id: UUID, path: str) -> bool:
    result = await db.execute(
        select(exists().where(BotSkillFile.skill_id == skill_id, BotSkillFile.path == path))
    )
    return result.scalar_one()


async def get_skill_file(db: AsyncSession, skill_id: UUID, path: str) -> BotSkillFile:
    result = await db.execute(
        select(BotSkillFile)
        .where(BotSkillFile.skill_id == skill_id, BotSkillFile.path == path)
        .execution_options(populate_existing=True)
    )
    return result.scalar_one()


async def create_skill_file(db: AsyncSession, *, skill_id: UUID, path: str, content: bytes) -> BotSkillFile:
    file = BotSkillFile(skill_id=skill_id, path=path, size=len(content), content=content)
    db.add(file)
    await db.flush()
    return file


async def update_skill_file(db: AsyncSession, *, file: BotSkillFile, content: bytes) -> BotSkillFile:
    file.content = content
    file.size = len(content)
    await db.flush()
    return file


async def delete_skill_file(db: AsyncSession, file: BotSkillFile) -> None:
    await db.delete(file)
    await db.flush()


async def delete_skill_files(db: AsyncSession, skill_id: UUID) -> None:
    await db.execute(delete(BotSkillFile).where(BotSkillFile.skill_id == skill_id))
    await db.flush()
