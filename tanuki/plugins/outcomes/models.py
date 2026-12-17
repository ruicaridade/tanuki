from datetime import datetime
from uuid import UUID

from sqlalchemy import DateTime, ForeignKey, Index, Text
from sqlalchemy.dialects.postgresql import ARRAY
from sqlalchemy.orm import Mapped, mapped_column

from tanuki.models.base import TanukiBase


class Expectation(TanukiBase):
    __tablename__ = "outcome_expectations"
    __table_args__ = (Index("ix_outcome_visibility", "bot_id", "memory_actor_id", "created_at"),)

    id: Mapped[UUID] = mapped_column(primary_key=True)
    bot_id: Mapped[UUID]
    memory_actor_id: Mapped[str]
    request_id: Mapped[UUID] = mapped_column(index=True)
    subject: Mapped[str]
    expectation: Mapped[str]
    evaluate_after: Mapped[datetime | None] = mapped_column(DateTime(timezone=True))
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True))


class Observation(TanukiBase):
    __tablename__ = "outcome_observations"

    id: Mapped[UUID] = mapped_column(primary_key=True)
    outcome_id: Mapped[UUID] = mapped_column(
        ForeignKey("outcome_expectations.id", ondelete="CASCADE"), index=True
    )
    source: Mapped[str]
    source_id: Mapped[UUID]
    result: Mapped[str]
    observation: Mapped[str]
    evidence: Mapped[list[str]] = mapped_column(ARRAY(Text))
    created_at: Mapped[datetime] = mapped_column(DateTime(timezone=True))
