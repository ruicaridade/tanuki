from datetime import datetime
from uuid import UUID

from sqlalchemy import DateTime, String, func
from sqlalchemy.orm import Mapped, mapped_column

from tanuki.models.base import TanukiBase


class BotRole(TanukiBase):
    __tablename__ = "aws_bot_roles"

    bot_id: Mapped[UUID] = mapped_column(primary_key=True)
    role_arn: Mapped[str] = mapped_column(String(2048))
    assigned_by: Mapped[UUID | None] = mapped_column()
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True), server_default=func.now())
    updated_at: Mapped[datetime] = mapped_column(
        DateTime(timezone=True),
        server_default=func.now(),
        onupdate=func.now(),
    )
