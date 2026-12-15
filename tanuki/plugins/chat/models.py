from datetime import datetime
from uuid import UUID

from sqlalchemy import DateTime, Index, String
from sqlalchemy.orm import Mapped, mapped_column

from tanuki.models.base import TanukiBase


class ChatThread(TanukiBase):
    __tablename__ = "dashboard_threads"
    __table_args__ = (Index("ix_dashboard_threads_inbox", "user_id", "archived", "last_message_id"),)

    id: Mapped[UUID] = mapped_column(primary_key=True)
    user_id: Mapped[UUID]
    bot_id: Mapped[UUID] = mapped_column(index=True)
    title: Mapped[str] = mapped_column(String(100))
    archived: Mapped[bool] = mapped_column(default=False)
    last_message_id: Mapped[UUID]
    updated_at: Mapped[datetime] = mapped_column(DateTime(timezone=True))
