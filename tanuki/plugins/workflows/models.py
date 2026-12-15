from typing import override
from uuid import UUID

from sqlalchemy import String
from sqlalchemy.dialects.postgresql import ARRAY, JSONB
from sqlalchemy.engine import Dialect
from sqlalchemy.orm import Mapped, mapped_column
from sqlalchemy.types import Integer, TypeDecorator

from tanuki.models.base import TanukiBase
from tanuki.plugins.workflows.schema import WorkflowGraph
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


class WorkflowDefinition(TanukiBase):
    __tablename__ = "dashboard_workflows"

    subscription_id: Mapped[UUID] = mapped_column(primary_key=True)
    bot_id: Mapped[UUID] = mapped_column(index=True)
    draft: Mapped[SubscriptionDetail | None] = mapped_column(DraftPayload)
    graph: Mapped[WorkflowGraph | None] = mapped_column(GraphPayload)
    title: Mapped[str] = mapped_column(String(90))
    positions: Mapped[list[int]] = mapped_column(ARRAY(Integer))
    destination: Mapped[str | None] = mapped_column(String(300))
