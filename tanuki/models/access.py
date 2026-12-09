from datetime import datetime
from uuid import UUID, uuid7

from sqlalchemy import DateTime, Enum, ForeignKey, UniqueConstraint, func
from sqlalchemy.orm import Mapped, mapped_column, relationship

from tanuki.models.base import TanukiBase
from tanuki.models.user import User
from tanuki.schema.access import BotAccessLevel


class BotGrant(TanukiBase):
    __tablename__ = "bot_grants"
    __table_args__ = (UniqueConstraint("bot_id", "user_id"),)

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    bot_id: Mapped[UUID] = mapped_column(ForeignKey("bots.id", ondelete="CASCADE"))
    user_id: Mapped[UUID] = mapped_column(ForeignKey("users.id", ondelete="CASCADE"))
    level: Mapped[BotAccessLevel] = mapped_column(Enum(BotAccessLevel, native_enum=False, length=16))
    granted_by: Mapped[UUID | None] = mapped_column(ForeignKey("users.id", ondelete="SET NULL"))
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), server_default=func.now())
    updated_at: Mapped[datetime] = mapped_column(
        DateTime(timezone=True),
        server_default=func.now(),
        onupdate=func.now(),
    )

    user: Mapped[User] = relationship(lazy="raise", foreign_keys=[user_id])
    granter: Mapped[User | None] = relationship(lazy="raise", foreign_keys=[granted_by])
