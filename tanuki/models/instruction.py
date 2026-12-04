from datetime import datetime
from uuid import UUID, uuid7

from sqlalchemy import DateTime, Enum, ForeignKey, Index, String, Text
from sqlalchemy.orm import Mapped, mapped_column

from tanuki.lib.clock import utc_now
from tanuki.models.base import TanukiBase
from tanuki.schema.instruction import InstructionUrgency


class Instruction(TanukiBase):
    __tablename__ = "instructions"
    __table_args__ = (Index("ix_instructions_bot_id_created_at", "bot_id", "created_at"),)

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    bot_id: Mapped[UUID] = mapped_column(ForeignKey("bots.id", ondelete="CASCADE"))
    summary: Mapped[str] = mapped_column(Text)
    urgency: Mapped[InstructionUrgency] = mapped_column(
        Enum(InstructionUrgency, native_enum=False, length=16)
    )
    session_id: Mapped[str] = mapped_column(String(100))
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), default=utc_now)
    revoked_at: Mapped[datetime | None] = mapped_column(DateTime(timezone=True))
