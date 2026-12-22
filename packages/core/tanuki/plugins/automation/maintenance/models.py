from uuid import UUID

from sqlalchemy.orm import Mapped, mapped_column

from tanuki.models.base import TanukiBase


class WorkflowRecovery(TanukiBase):
    __tablename__ = "workflow_recovery"

    workflow_id: Mapped[UUID] = mapped_column(primary_key=True)
    event_id: Mapped[UUID]
