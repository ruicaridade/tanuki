from datetime import datetime
from uuid import UUID

from sqlalchemy import DateTime, ForeignKey, Index, String, func
from sqlalchemy.orm import Mapped, mapped_column

from tanuki.models.base import TanukiBase
from tanuki.models.types import SessionContextPayload
from tanuki.schema.harness import HarnessState


class BotSession(TanukiBase):
    __tablename__ = "bot_sessions"
    __table_args__ = (Index("ix_bot_sessions_bot_id_memory_actor_id", "bot_id", "memory_actor_id"),)

    id: Mapped[str] = mapped_column(String(100), primary_key=True)
    bot_id: Mapped[UUID] = mapped_column(ForeignKey("bots.id", ondelete="CASCADE"))
    memory_actor_id: Mapped[str] = mapped_column(String(100))
    context: Mapped[HarnessState | None] = mapped_column(SessionContextPayload)
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), server_default=func.now())
    updated_at: Mapped[datetime] = mapped_column(
        DateTime(timezone=True),
        server_default=func.now(),
        onupdate=func.now(),
    )
