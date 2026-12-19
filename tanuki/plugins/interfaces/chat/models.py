from datetime import datetime
from uuid import UUID

from sqlalchemy import DateTime, Enum, Index, String, text
from sqlalchemy.orm import Mapped, mapped_column, query_expression

from tanuki.models.base import TanukiBase
from tanuki.plugins.interfaces.chat.schema import ThreadStatus


class ChatThread(TanukiBase):
    __tablename__ = "dashboard_threads"
    __table_args__ = (
        Index("ix_dashboard_threads_inbox", "user_id", "archived", "last_message_id"),
        Index("ix_dashboard_threads_active_time", "updated_at", postgresql_where=text("archived IS FALSE")),
    )

    id: Mapped[UUID] = mapped_column(primary_key=True)
    user_id: Mapped[UUID]
    bot_id: Mapped[UUID] = mapped_column(index=True)
    title: Mapped[str] = mapped_column(String(100))
    archived: Mapped[bool] = mapped_column(default=False)
    status: Mapped[ThreadStatus] = mapped_column(
        Enum(ThreadStatus, native_enum=False), default=ThreadStatus.WORKING
    )
    awaiting_approval: Mapped[bool] = query_expression(expire_on_flush=False)
    last_message_id: Mapped[UUID]
    updated_at: Mapped[datetime] = mapped_column(DateTime(timezone=True))
