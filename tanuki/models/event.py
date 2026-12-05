from datetime import datetime
from uuid import UUID, uuid7

from sqlalchemy import DateTime, Enum, ForeignKey, Index, String, Text, UniqueConstraint
from sqlalchemy.orm import Mapped, mapped_column, relationship

from tanuki.lib.clock import utc_now
from tanuki.models.base import TanukiBase
from tanuki.models.bot import Bot
from tanuki.models.slack import SlackApp
from tanuki.models.types import EventPayload
from tanuki.schema.delivery import DeliveryReason, DeliveryStatus
from tanuki.schema.events.base import Event


class EventRecord(TanukiBase):
    __tablename__ = "events"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    type: Mapped[str] = mapped_column(String(64))
    key: Mapped[str] = mapped_column(String(200), unique=True)
    payload: Mapped[Event] = mapped_column(EventPayload)
    received_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utc_now)


class Delivery(TanukiBase):
    __tablename__ = "deliveries"
    __table_args__ = (
        UniqueConstraint("event_id", "bot_id"),
        Index("ix_deliveries_status_available_at", "status", "available_at"),
        Index("ix_deliveries_bot_id_conversation_key", "bot_id", "conversation_key"),
    )

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    event_id: Mapped[UUID] = mapped_column(ForeignKey("events.id", ondelete="CASCADE"))
    bot_id: Mapped[UUID] = mapped_column(ForeignKey("bots.id", ondelete="CASCADE"))
    slack_app_id: Mapped[UUID] = mapped_column(ForeignKey("slack_apps.id", ondelete="CASCADE"))
    reason: Mapped[DeliveryReason] = mapped_column(Enum(DeliveryReason, native_enum=False, length=16))
    status: Mapped[DeliveryStatus] = mapped_column(Enum(DeliveryStatus, native_enum=False, length=16))
    conversation_key: Mapped[str] = mapped_column(String(128))
    actor_id: Mapped[str] = mapped_column(String(100))
    from_bot: Mapped[bool]
    attempts: Mapped[int] = mapped_column(default=0)
    available_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utc_now)
    lease_expires_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True))
    reply_ts: Mapped[str | None] = mapped_column(String(32))
    failure_reason: Mapped[str | None] = mapped_column(Text)
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utc_now)
    updated_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utc_now, onupdate=utc_now)

    event: Mapped[EventRecord] = relationship(lazy="raise")
    bot: Mapped[Bot] = relationship(lazy="raise")
    slack_app: Mapped[SlackApp] = relationship(lazy="raise")
