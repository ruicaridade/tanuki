from datetime import datetime
from uuid import UUID

from pydantic import JsonValue
from sqlalchemy import DateTime, ForeignKey, Index, String, text
from sqlalchemy.dialects.postgresql import JSONB
from sqlalchemy.orm import Mapped, mapped_column

from tanuki.lib.clock import utc_now
from tanuki.models.base import TanukiBase


class EventRecord(TanukiBase):
    __tablename__ = "events"
    __table_args__ = (
        Index("ix_events_correlation_id", "correlation_id"),
        Index("ix_events_causation_id", "causation_id"),
        Index("ix_events_occurred_at", "occurred_at"),
        Index(
            "ix_events_conversation",
            "type",
            text("(payload ->> 'bot_id')"),
            text("(payload ->> 'conversation_key')"),
            "occurred_at",
            "id",
        ),
    )

    id: Mapped[UUID] = mapped_column(primary_key=True)
    type: Mapped[str] = mapped_column(String(100))
    key: Mapped[str] = mapped_column(String(300), unique=True)
    payload: Mapped[dict[str, JsonValue]] = mapped_column(JSONB)
    occurred_at: Mapped[datetime] = mapped_column(DateTime(timezone=True))
    causation_id: Mapped[UUID | None]
    correlation_id: Mapped[UUID]
    trace_parent: Mapped[str | None] = mapped_column(String(64))
    hops: Mapped[int]
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utc_now)


class EventKey(TanukiBase):
    __tablename__ = "event_keys"

    key: Mapped[str] = mapped_column(String(300), primary_key=True)


class EventReaction(TanukiBase):
    __tablename__ = "event_reactions"
    __table_args__ = (
        Index("ix_event_reactions_chain", "correlation_id"),
        Index("ix_event_reactions_partition", "queue", "partition"),
    )

    event_id: Mapped[UUID] = mapped_column(ForeignKey("events.id"), primary_key=True)
    hook: Mapped[str] = mapped_column(primary_key=True)
    correlation_id: Mapped[UUID]
    queue: Mapped[str]
    partition: Mapped[str | None]
    operation_id: Mapped[UUID | None]
    failure_id: Mapped[UUID | None] = mapped_column(unique=True)


class TurnCheckpoint(TanukiBase):
    __tablename__ = "turn_checkpoints"

    request_id: Mapped[UUID] = mapped_column(ForeignKey("events.id", ondelete="CASCADE"), primary_key=True)
    step: Mapped[str] = mapped_column(primary_key=True)
    result: Mapped[str | None]
    operation_id: Mapped[UUID | None]
