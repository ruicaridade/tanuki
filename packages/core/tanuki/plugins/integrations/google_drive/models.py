from datetime import datetime
from uuid import UUID

from pydantic import JsonValue
from sqlalchemy import DateTime, String, Uuid
from sqlalchemy.dialects.postgresql import ARRAY, JSONB
from sqlalchemy.orm import Mapped, mapped_column

from tanuki.models.base import TanukiBase


class GoogleDriveSnapshot(TanukiBase):
    __tablename__ = "google_drive_snapshots"

    connection_id: Mapped[UUID] = mapped_column(primary_key=True)
    target_id: Mapped[str] = mapped_column(String(200), primary_key=True)
    checked_at: Mapped[datetime] = mapped_column(DateTime(timezone=True))
    subscription_ids: Mapped[list[UUID]] = mapped_column(ARRAY(Uuid))
    files: Mapped[dict[str, JsonValue]] = mapped_column(JSONB)
