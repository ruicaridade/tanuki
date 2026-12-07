from datetime import datetime
from uuid import UUID

from pydantic import JsonValue
from sqlalchemy import DateTime, Enum, ForeignKey, Index, String, Text, UniqueConstraint
from sqlalchemy.dialects.postgresql import JSONB
from sqlalchemy.orm import Mapped, mapped_column, relationship

from tanuki.lib.clock import utc_now
from tanuki.models.base import TanukiBase
from tanuki.schema.invocation import InvocationStatus


class EventRecord(TanukiBase):
    __tablename__ = "events"
    __table_args__ = (
        Index("ix_events_correlation_id", "correlation_id"),
        Index("ix_events_causation_id", "causation_id"),
        Index("ix_events_occurred_at", "occurred_at"),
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


class Invocation(TanukiBase):
    __tablename__ = "invocations"
    __table_args__ = (
        UniqueConstraint("event_id", "handler"),
        Index("ix_invocations_status_available_at", "status", "available_at"),
    )

    id: Mapped[UUID] = mapped_column(primary_key=True)
    event_id: Mapped[UUID] = mapped_column(ForeignKey("events.id", ondelete="CASCADE"))
    handler: Mapped[str] = mapped_column(String(200))
    status: Mapped[InvocationStatus] = mapped_column(Enum(InvocationStatus, native_enum=False, length=16))
    attempts: Mapped[int] = mapped_column(default=0)
    max_attempts: Mapped[int]
    available_at: Mapped[datetime] = mapped_column(DateTime(timezone=True))
    lease_expires_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True))
    failure_reason: Mapped[str | None] = mapped_column(Text)
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utc_now)
    updated_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utc_now, onupdate=utc_now)

    event: Mapped[EventRecord] = relationship(lazy="raise")


class InvocationKey(TanukiBase):
    __tablename__ = "invocation_keys"
    __table_args__ = (Index("ix_invocation_keys_key", "key"),)

    invocation_id: Mapped[UUID] = mapped_column(
        ForeignKey("invocations.id", ondelete="CASCADE"), primary_key=True
    )
    key: Mapped[str] = mapped_column(String(300), primary_key=True)
    limit: Mapped[int]
