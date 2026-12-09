from datetime import datetime
from uuid import UUID

from sqlalchemy import DateTime, String, func
from sqlalchemy.orm import Mapped, mapped_column

from tanuki.models.base import TanukiBase


class BrowserSession(TanukiBase):
    __tablename__ = "browser_sessions"

    session_id: Mapped[str] = mapped_column(String(100), primary_key=True)
    bot_id: Mapped[UUID] = mapped_column(index=True)
    browser_id: Mapped[str] = mapped_column(String(100))
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), server_default=func.now())
    updated_at: Mapped[datetime] = mapped_column(
        DateTime(timezone=True),
        server_default=func.now(),
        onupdate=func.now(),
    )
