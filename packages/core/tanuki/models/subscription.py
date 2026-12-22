from datetime import datetime
from uuid import UUID, uuid7

from sqlalchemy import DateTime, Enum, ForeignKey, Index, String, Text
from sqlalchemy.orm import Mapped, mapped_column

from tanuki.lib.clock import utc_now
from tanuki.models.base import TanukiBase
from tanuki.models.types import ConversationPayload, SubscriptionFilterPayload
from tanuki.schema.conversation import Conversation
from tanuki.schema.events.bot import TurnDelivery
from tanuki.schema.subscription import SubscriptionFilter, SubscriptionOrigin


class Subscription(TanukiBase):
    __tablename__ = "subscriptions"
    __table_args__ = (Index("ix_subscriptions_event_type", "event_type"),)

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    bot_id: Mapped[UUID] = mapped_column(ForeignKey("bots.id", ondelete="CASCADE"))
    event_type: Mapped[str] = mapped_column(String(100))
    filter: Mapped[SubscriptionFilter] = mapped_column(SubscriptionFilterPayload)
    instruction: Mapped[str | None] = mapped_column(Text)
    delivery: Mapped[TurnDelivery] = mapped_column(Enum(TurnDelivery, native_enum=False, length=16))
    origin: Mapped[SubscriptionOrigin] = mapped_column(
        Enum(SubscriptionOrigin, native_enum=False, length=16), server_default=SubscriptionOrigin.USER.name
    )
    created_by: Mapped[str] = mapped_column(String(100))
    created_by_user_id: Mapped[UUID | None] = mapped_column(ForeignKey("users.id", ondelete="SET NULL"))
    expires_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True))
    home: Mapped[Conversation | None] = mapped_column(ConversationPayload)
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utc_now)
