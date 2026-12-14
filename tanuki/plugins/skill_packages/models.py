from datetime import datetime
from uuid import UUID, uuid7

from sqlalchemy import DateTime, ForeignKey, Index, LargeBinary, String, Text, UniqueConstraint, text
from sqlalchemy.orm import Mapped, mapped_column, relationship

from tanuki.models.base import TanukiBase


class SkillPackage(TanukiBase):
    __tablename__ = "skill_packages"
    __table_args__ = (UniqueConstraint("repository", "directory"),)

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    repository: Mapped[str] = mapped_column(String(140))
    directory: Mapped[str] = mapped_column(String(255))
    releases_only: Mapped[bool]
    checked_revision: Mapped[str | None] = mapped_column(String(64))
    credential: Mapped[str | None] = mapped_column(Text)
    name: Mapped[str | None] = mapped_column(String(128))
    version: Mapped[str | None] = mapped_column(String(128))
    revision: Mapped[str | None] = mapped_column(String(64))
    request_id: Mapped[UUID | None]
    checked_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True))
    error: Mapped[str | None] = mapped_column(Text)
    skipped: Mapped[int] = mapped_column(default=0)
    skills: Mapped[list[PackageSkill]] = relationship(
        lazy="raise", passive_deletes=True, cascade="all, delete-orphan", order_by="PackageSkill.name"
    )


class PackageSkill(TanukiBase):
    __tablename__ = "package_skills"
    __table_args__ = (
        UniqueConstraint("package_id", "name"),
        Index("ix_enabled_skill_name", "name", unique=True, postgresql_where=text("enabled")),
    )

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    package_id: Mapped[UUID] = mapped_column(ForeignKey("skill_packages.id", ondelete="CASCADE"))
    name: Mapped[str] = mapped_column(String(64))
    description: Mapped[str] = mapped_column(Text)
    enabled: Mapped[bool] = mapped_column(default=False)


class PackageFile(TanukiBase):
    __tablename__ = "package_skill_files"

    skill_id: Mapped[UUID] = mapped_column(
        ForeignKey("package_skills.id", ondelete="CASCADE"), primary_key=True
    )
    path: Mapped[str] = mapped_column(String(255), primary_key=True)
    content: Mapped[bytes] = mapped_column(LargeBinary)
