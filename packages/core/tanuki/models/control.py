from datetime import datetime
from decimal import Decimal
from uuid import UUID, uuid7

from sqlalchemy import DateTime, ForeignKey, Index, Text
from sqlalchemy.dialects.postgresql import ARRAY, JSONB
from sqlalchemy.orm import Mapped, mapped_column

from tanuki.models.base import TanukiBase
from tanuki.schema.connection import JsonObject


class BotControl(TanukiBase):
    __tablename__ = "bot_controls"

    bot_id: Mapped[UUID] = mapped_column(ForeignKey("bots.id", ondelete="CASCADE"), primary_key=True)
    paused: Mapped[bool]
    hourly_usd: Mapped[Decimal | None]
    daily_usd: Mapped[Decimal | None]
    hourly_requests: Mapped[int | None]
    daily_requests: Mapped[int | None]
    approval_tools: Mapped[list[str]] = mapped_column(ARRAY(Text))
    tool_grants: Mapped[list[JsonObject]] = mapped_column(JSONB, server_default="[]")
    denied_tools: Mapped[list[str]] = mapped_column(ARRAY(Text), server_default="{}")

    @property
    def spending_limited(self) -> bool:
        return self.hourly_usd is not None or self.daily_usd is not None

    @property
    def limited(self) -> bool:
        return self.spending_limited or self.hourly_requests is not None or self.daily_requests is not None


class RequestCharge(TanukiBase):
    __tablename__ = "bot_request_charges"
    __table_args__ = (Index("ix_request_charges_bot_time", "bot_id", "created_at"),)
    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    bot_id: Mapped[UUID] = mapped_column(ForeignKey("bots.id", ondelete="CASCADE"))
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True))
    cost_usd: Mapped[Decimal | None]


class ToolApproval(TanukiBase):
    __tablename__ = "tool_approvals"
    __table_args__ = (Index("ix_approval_request_step", "request_id", "step", unique=True),)
    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    bot_id: Mapped[UUID] = mapped_column(ForeignKey("bots.id", ondelete="CASCADE"), index=True)
    request_id: Mapped[UUID]
    workflow_id: Mapped[str]
    step: Mapped[str]
    tool: Mapped[str]
    arguments: Mapped[str]
    expires_at: Mapped[datetime] = mapped_column(DateTime(timezone=True))
    approved: Mapped[bool | None]
    reviewer_id: Mapped[UUID | None]
