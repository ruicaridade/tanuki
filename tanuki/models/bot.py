from datetime import datetime
from uuid import UUID, uuid7

from sqlalchemy import JSON, DateTime, Enum, String, Text, func
from sqlalchemy.orm import Mapped, mapped_column

from tanuki.models.base import TanukiBase
from tanuki.schema.bot import BotStatus


class Bot(TanukiBase):
    __tablename__ = "bots"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    name: Mapped[str] = mapped_column(String(32), unique=True)
    description: Mapped[str] = mapped_column(Text)
    soul: Mapped[str] = mapped_column(Text)
    instructions: Mapped[str | None] = mapped_column(Text)
    dreamed_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True))
    model_id: Mapped[str] = mapped_column(String(200))
    tools: Mapped[list[str]] = mapped_column(JSON)
    builtin: Mapped[bool]
    status: Mapped[BotStatus] = mapped_column(Enum(BotStatus, native_enum=False, length=16))
    failure_reason: Mapped[str | None] = mapped_column(Text)
    harness_id: Mapped[str | None] = mapped_column(String(64))
    harness_arn: Mapped[str | None] = mapped_column(String(200))
    harness_version: Mapped[str | None] = mapped_column(String(8))
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), server_default=func.now())
    updated_at: Mapped[datetime] = mapped_column(
        DateTime(timezone=True),
        server_default=func.now(),
        onupdate=func.now(),
    )
