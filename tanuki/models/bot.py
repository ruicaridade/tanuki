from datetime import datetime
from uuid import UUID, uuid7

from sqlalchemy import JSON, DateTime, Enum, String, Text, func, text
from sqlalchemy.orm import Mapped, mapped_column

from tanuki.models.base import TanukiBase
from tanuki.models.types import BotAvatarPayload, BotConfigPayload
from tanuki.schema.avatar import BotAvatar
from tanuki.schema.bot import BotConfig, BotStatus


class Bot(TanukiBase):
    __tablename__ = "bots"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    name: Mapped[str] = mapped_column(String(32), unique=True)
    display_name: Mapped[str] = mapped_column(String(35))
    description: Mapped[str] = mapped_column(Text)
    soul: Mapped[str] = mapped_column(Text)
    model_id: Mapped[str] = mapped_column(String(200))
    tools: Mapped[list[str]] = mapped_column(JSON)
    config: Mapped[BotConfig] = mapped_column(BotConfigPayload, server_default=text("'{}'::jsonb"))
    avatar: Mapped[BotAvatar] = mapped_column(BotAvatarPayload)
    builtin: Mapped[bool]
    status: Mapped[BotStatus] = mapped_column(Enum(BotStatus, native_enum=False, length=16))
    failure_reason: Mapped[str | None] = mapped_column(Text)
    harness_id: Mapped[str | None] = mapped_column(String(64))
    harness_arn: Mapped[str | None] = mapped_column(String(200))
    harness_version: Mapped[str | None] = mapped_column(String(8))
    memory_id: Mapped[str | None] = mapped_column(String(100))
    memory_arn: Mapped[str | None] = mapped_column(String(200))
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), server_default=func.now())
    updated_at: Mapped[datetime] = mapped_column(
        DateTime(timezone=True),
        server_default=func.now(),
        onupdate=func.now(),
    )
