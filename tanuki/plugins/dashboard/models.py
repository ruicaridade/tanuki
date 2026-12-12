from uuid import UUID

from sqlalchemy import String
from sqlalchemy.dialects.postgresql import ARRAY
from sqlalchemy.orm import Mapped, mapped_column
from sqlalchemy.types import Integer

from tanuki.models.base import TanukiBase


class WorkflowLayout(TanukiBase):
    __tablename__ = "dashboard_workflows"

    subscription_id: Mapped[UUID] = mapped_column(primary_key=True)
    bot_id: Mapped[UUID] = mapped_column(index=True)
    title: Mapped[str] = mapped_column(String(90))
    positions: Mapped[list[int]] = mapped_column(ARRAY(Integer))
    destination: Mapped[str | None] = mapped_column(String(300))
