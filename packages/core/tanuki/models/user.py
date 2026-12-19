from datetime import datetime
from uuid import UUID, uuid7

from sqlalchemy import DateTime, ForeignKey, String, UniqueConstraint, func
from sqlalchemy.orm import Mapped, mapped_column, relationship

from tanuki.models.base import TanukiBase

ACTOR_PREFIX = "user-"


class User(TanukiBase):
    __tablename__ = "users"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    email: Mapped[str] = mapped_column(String(320), unique=True)
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), server_default=func.now())

    @property
    def actor_id(self) -> str:
        return f"{ACTOR_PREFIX}{self.id.hex}"


class Identity(TanukiBase):
    __tablename__ = "identities"
    __table_args__ = (UniqueConstraint("plugin", "external_id"),)

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    plugin: Mapped[str] = mapped_column(String(50))
    external_id: Mapped[str] = mapped_column(String(200))
    user_id: Mapped[UUID] = mapped_column(ForeignKey("users.id", ondelete="CASCADE"))
    email: Mapped[str] = mapped_column(String(320))
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), server_default=func.now())

    user: Mapped[User] = relationship(lazy="raise")
