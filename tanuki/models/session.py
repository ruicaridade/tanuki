from datetime import datetime
from uuid import UUID, uuid7

from pydantic_ai.messages import ModelMessage
from sqlalchemy import Computed, DateTime, Enum, ForeignKey, Index, String, Text, UniqueConstraint, func, text
from sqlalchemy.dialects.postgresql import TSVECTOR
from sqlalchemy.orm import Mapped, mapped_column

from tanuki.models.base import TanukiBase
from tanuki.models.types import ModelMessagePayload, ModelMessagesPayload
from tanuki.schema.transcript import TranscriptRole


class BotSession(TanukiBase):
    __tablename__ = "bot_sessions"
    __table_args__ = (Index("ix_bot_sessions_bot_id_memory_actor_id", "bot_id", "memory_actor_id"),)

    id: Mapped[str] = mapped_column(String(100), primary_key=True)
    bot_id: Mapped[UUID] = mapped_column(ForeignKey("bots.id", ondelete="CASCADE"))
    memory_actor_id: Mapped[str] = mapped_column(String(100))
    context: Mapped[list[ModelMessage]] = mapped_column(
        ModelMessagesPayload, server_default=text("'[]'::jsonb")
    )
    message_count: Mapped[int] = mapped_column(server_default=text("0"))
    workspace_id: Mapped[str | None] = mapped_column(String(100))
    browser_id: Mapped[str | None] = mapped_column(String(100))
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), server_default=func.now())
    updated_at: Mapped[datetime] = mapped_column(
        DateTime(timezone=True),
        server_default=func.now(),
        onupdate=func.now(),
    )


class BotSessionMessage(TanukiBase):
    __tablename__ = "bot_session_messages"
    __table_args__ = (
        UniqueConstraint("session_id", "position"),
        Index("ix_bot_session_messages_search", "search", postgresql_using="gin"),
    )

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    session_id: Mapped[str] = mapped_column(ForeignKey("bot_sessions.id", ondelete="CASCADE"))
    position: Mapped[int]
    role: Mapped[TranscriptRole] = mapped_column(Enum(TranscriptRole, native_enum=False, length=16))
    text: Mapped[str] = mapped_column(Text)
    message: Mapped[ModelMessage] = mapped_column(ModelMessagePayload)
    search: Mapped[str] = mapped_column(TSVECTOR, Computed("to_tsvector('english', text)", persisted=True))
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), server_default=func.now())
