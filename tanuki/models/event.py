from datetime import datetime
from uuid import UUID

from pydantic import JsonValue
from sqlalchemy import DateTime, Index, String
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
