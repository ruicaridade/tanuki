from datetime import datetime
from uuid import UUID, uuid7

from pydantic import JsonValue
from sqlalchemy import Computed, DateTime, Enum, ForeignKey, Index, String, Text, UniqueConstraint, func
from sqlalchemy.dialects.postgresql import TSVECTOR
from sqlalchemy.orm import Mapped, mapped_column

from tanuki.models.base import TanukiBase
from tanuki.models.types import MessagePayload
from tanuki.plugins.capabilities.memory.schema import TranscriptRole


class MemoryMessage(TanukiBase):
    __tablename__ = "memory_messages"
    __table_args__ = (
        UniqueConstraint("session_id", "position"),
        Index("ix_memory_messages_bot_id_memory_actor_id", "bot_id", "memory_actor_id"),
        Index("ix_memory_messages_search", "search", postgresql_using="gin"),
    )

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    reply_to_request_id: Mapped[UUID | None] = mapped_column(unique=True)
    session_id: Mapped[str] = mapped_column(String(100))
    bot_id: Mapped[UUID]
    memory_actor_id: Mapped[str] = mapped_column(String(100))
    position: Mapped[int]
    role: Mapped[TranscriptRole] = mapped_column(Enum(TranscriptRole, native_enum=False, length=16))
    text: Mapped[str] = mapped_column(Text)
    message: Mapped[JsonValue] = mapped_column(MessagePayload, nullable=False)
    search: Mapped[str] = mapped_column(TSVECTOR, Computed("to_tsvector('english', text)", persisted=True))
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), server_default=func.now())


class MemoryReaction(TanukiBase):
    __tablename__ = "memory_reactions"
    __table_args__ = (Index("ix_memory_reactions_emoji_message", "emoji", "message_id"),)

    id: Mapped[UUID] = mapped_column(primary_key=True)
    message_id: Mapped[UUID] = mapped_column(ForeignKey("memory_messages.id", ondelete="CASCADE"), index=True)
    actor_id: Mapped[str]
    emoji: Mapped[str]
    added: Mapped[bool]
    occurred_at: Mapped[datetime] = mapped_column(DateTime(timezone=True))
