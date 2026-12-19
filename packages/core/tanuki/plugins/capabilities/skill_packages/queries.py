from collections.abc import Sequence
from datetime import datetime
from uuid import UUID

from sqlalchemy import Row, delete, select
from sqlalchemy.ext.asyncio import AsyncSession
from sqlalchemy.orm import selectinload

from tanuki.plugins.capabilities.skill_packages.models import PackageFile, PackageSkill, SkillPackage


async def list_packages(db: AsyncSession) -> Sequence[SkillPackage]:
    return (
        await db.scalars(
            select(SkillPackage)
            .options(selectinload(SkillPackage.skills))
            .order_by(SkillPackage.repository, SkillPackage.directory)
        )
    ).all()


async def list_package_ids(db: AsyncSession) -> Sequence[UUID]:
    return (await db.scalars(select(SkillPackage.id).order_by(SkillPackage.id))).all()


async def find_package(db: AsyncSession, package_id: UUID, lock: bool = False) -> SkillPackage | None:
    statement = select(SkillPackage).where(SkillPackage.id == package_id)
    if lock:
        statement = (
            statement.with_for_update()
            .execution_options(populate_existing=True)
            .options(selectinload(SkillPackage.skills))
        )
    return await db.scalar(statement)


async def create_package(
    db: AsyncSession, repository: str, directory: str, credential: str | None, releases_only: bool
) -> SkillPackage:
    package = SkillPackage(
        repository=repository, directory=directory, credential=credential, releases_only=releases_only
    )
    db.add(package)
    await db.flush()
    return package


async def update_request(
    db: AsyncSession, package: SkillPackage, request_id: UUID, credential: str | None
) -> None:
    package.request_id = request_id
    package.credential = credential
    package.error = None
    await db.flush()


async def update_check(
    db: AsyncSession, package: SkillPackage, checked_at: datetime, error: str | None, revision: str | None
) -> None:
    package.request_id = None
    package.checked_at = checked_at
    package.checked_revision = revision
    package.error = error
    await db.flush()


async def update_package(
    db: AsyncSession, package: SkillPackage, *, revision: str, name: str, version: str | None, skipped: int
) -> None:
    package.revision = revision
    package.name = name
    package.version = version
    package.skipped = skipped
    await db.flush()


async def delete_skills(db: AsyncSession, package_id: UUID) -> None:
    await db.execute(delete(PackageSkill).where(PackageSkill.package_id == package_id))
    await db.flush()


async def create_skills(
    db: AsyncSession, skills: Sequence[PackageSkill], files: Sequence[PackageFile]
) -> None:
    db.add_all(skills)
    await db.flush()
    db.add_all(files)
    await db.flush()


async def update_skill(db: AsyncSession, skill: PackageSkill, enabled: bool) -> None:
    skill.enabled = enabled
    await db.flush()


async def delete_package(db: AsyncSession, package: SkillPackage) -> None:
    await db.delete(package)
    await db.flush()


async def list_enabled_skills(db: AsyncSession) -> Sequence[Row[str | None, str, str]]:
    result = await db.execute(
        select(SkillPackage.name, PackageSkill.name, PackageSkill.description)
        .join(SkillPackage, SkillPackage.id == PackageSkill.package_id)
        .where(PackageSkill.enabled)
        .order_by(SkillPackage.name, PackageSkill.name)
    )
    return result.all()


async def list_enabled_files(db: AsyncSession) -> Sequence[Row[str, str, bytes]]:
    result = await db.execute(
        select(PackageSkill.name, PackageFile.path, PackageFile.content)
        .join(PackageFile, PackageFile.skill_id == PackageSkill.id)
        .where(PackageSkill.enabled)
    )
    return result.all()
