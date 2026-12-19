from datetime import datetime
from uuid import UUID, uuid7

from sqlalchemy import DateTime, ForeignKey, Integer, LargeBinary, String, Text, UniqueConstraint, func
from sqlalchemy.orm import Mapped, mapped_column, relationship

from tanuki.models.base import TanukiBase


class BotSkillFile(TanukiBase):
    __tablename__ = "bot_skill_files"
    __table_args__ = (UniqueConstraint("skill_id", "path"),)

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    skill_id: Mapped[UUID] = mapped_column(ForeignKey("bot_skills.id", ondelete="CASCADE"))
    path: Mapped[str] = mapped_column(String(255))
    size: Mapped[int] = mapped_column(Integer)
    content: Mapped[bytes] = mapped_column(LargeBinary)
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), server_default=func.now())
    updated_at: Mapped[datetime] = mapped_column(
        DateTime(timezone=True),
        server_default=func.now(),
        onupdate=func.now(),
    )


class BotSkill(TanukiBase):
    __tablename__ = "bot_skills"
    __table_args__ = (UniqueConstraint("bot_id", "name"),)

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    bot_id: Mapped[UUID] = mapped_column(ForeignKey("bots.id", ondelete="CASCADE"))
    name: Mapped[str] = mapped_column(String(64))
    description: Mapped[str] = mapped_column(Text)
    updated_by: Mapped[UUID | None] = mapped_column(ForeignKey("users.id", ondelete="SET NULL"))
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), server_default=func.now())
    updated_at: Mapped[datetime] = mapped_column(
        DateTime(timezone=True),
        server_default=func.now(),
        onupdate=func.now(),
    )

    files: Mapped[list[BotSkillFile]] = relationship(
        lazy="raise", order_by=BotSkillFile.path, cascade="all, delete-orphan", passive_deletes=True
    )
