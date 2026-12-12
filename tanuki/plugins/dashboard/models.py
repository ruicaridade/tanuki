from datetime import datetime
from typing import override
from uuid import UUID

from sqlalchemy import DateTime, Index, String
from sqlalchemy.dialects.postgresql import ARRAY, JSONB
from sqlalchemy.engine import Dialect
from sqlalchemy.orm import Mapped, mapped_column
from sqlalchemy.types import Integer, TypeDecorator

from tanuki.models.base import TanukiBase
from tanuki.plugins.dashboard.schema import WorkflowGraph
from tanuki.schema.subscription import SubscriptionDetail


class GraphPayload(TypeDecorator[WorkflowGraph]):
    impl = JSONB
    cache_ok = True

    @override
    def process_bind_param(self, value: WorkflowGraph | None, dialect: Dialect) -> object:
        return value.model_dump(mode="json") if value else None

    @override
    def process_result_value(self, value: object, dialect: Dialect) -> WorkflowGraph | None:
        return WorkflowGraph.model_validate(value) if value is not None else None


class DraftPayload(TypeDecorator[SubscriptionDetail]):
    impl = JSONB(none_as_null=True)
    cache_ok = True

    @override
    def process_bind_param(self, value: SubscriptionDetail | None, dialect: Dialect) -> object:
        return value.model_dump(mode="json") if value else None

    @override
    def process_result_value(self, value: object, dialect: Dialect) -> SubscriptionDetail | None:
        return SubscriptionDetail.model_validate(value) if value is not None else None


class WorkflowLayout(TanukiBase):
    __tablename__ = "dashboard_workflows"

    subscription_id: Mapped[UUID] = mapped_column(primary_key=True)
    bot_id: Mapped[UUID] = mapped_column(index=True)
    draft: Mapped[SubscriptionDetail | None] = mapped_column(DraftPayload)
    graph: Mapped[WorkflowGraph | None] = mapped_column(GraphPayload)
    title: Mapped[str] = mapped_column(String(90))
    positions: Mapped[list[int]] = mapped_column(ARRAY(Integer))
    destination: Mapped[str | None] = mapped_column(String(300))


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
