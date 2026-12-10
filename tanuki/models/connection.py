from datetime import datetime
from uuid import UUID, uuid7

from pydantic import JsonValue
from sqlalchemy import DateTime, ForeignKey, String, Text, UniqueConstraint, func
from sqlalchemy.dialects.postgresql import JSONB
from sqlalchemy.orm import Mapped, mapped_column, relationship

from tanuki.models.base import TanukiBase


class Connection(TanukiBase):
    __tablename__ = "connections"
    __table_args__ = (UniqueConstraint("plugin", "name"),)

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    plugin: Mapped[str] = mapped_column(String(50))
    name: Mapped[str] = mapped_column(String(50))
    credential: Mapped[str] = mapped_column(Text)
    settings: Mapped[dict[str, JsonValue]] = mapped_column(JSONB)
    created_by: Mapped[UUID | None] = mapped_column(ForeignKey("users.id", ondelete="SET NULL"))
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), server_default=func.now())
    updated_at: Mapped[datetime] = mapped_column(
        DateTime(timezone=True),
        server_default=func.now(),
        onupdate=func.now(),
    )


class BotConnection(TanukiBase):
    __tablename__ = "bot_connections"
    __table_args__ = (UniqueConstraint("bot_id", "plugin"),)

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    bot_id: Mapped[UUID] = mapped_column(ForeignKey("bots.id", ondelete="CASCADE"))
    connection_id: Mapped[UUID] = mapped_column(ForeignKey("connections.id", ondelete="RESTRICT"), index=True)
    plugin: Mapped[str] = mapped_column(String(50))
    settings: Mapped[dict[str, JsonValue]] = mapped_column(JSONB)
    assigned_by: Mapped[UUID | None] = mapped_column(ForeignKey("users.id", ondelete="SET NULL"))
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), server_default=func.now())
    updated_at: Mapped[datetime] = mapped_column(
        DateTime(timezone=True),
        server_default=func.now(),
        onupdate=func.now(),
    )

    connection: Mapped[Connection] = relationship(lazy="raise")
