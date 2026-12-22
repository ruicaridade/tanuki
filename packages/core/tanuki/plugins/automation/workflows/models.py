from typing import Any, override
from uuid import UUID, uuid7

from pydantic import JsonValue
from sqlalchemy import String
from sqlalchemy.dialects.postgresql import ARRAY, JSONB
from sqlalchemy.engine import Dialect
from sqlalchemy.orm import Mapped, mapped_column
from sqlalchemy.types import Integer, TypeDecorator

from tanuki.models.base import TanukiBase
from tanuki.plugins.automation.workflows.schema import Automation, WorkflowCreate, WorkflowGraph
from tanuki.schema.subscription import SubscriptionDetail


class GraphPayload(TypeDecorator[WorkflowGraph]):
    impl = JSONB
    cache_ok = True

    @override
    def process_bind_param(self, value: WorkflowGraph | None, dialect: Dialect) -> dict[str, Any] | None:
        return value.model_dump(mode="json") if value else None

    @override
    def process_result_value(self, value: JsonValue, dialect: Dialect) -> WorkflowGraph | None:
        return WorkflowGraph.model_validate(value) if value is not None else None


class DraftPayload(TypeDecorator[SubscriptionDetail]):
    impl = JSONB(none_as_null=True)
    cache_ok = True

    @override
    def process_bind_param(self, value: SubscriptionDetail | None, dialect: Dialect) -> dict[str, Any] | None:
        return value.model_dump(mode="json") if value else None

    @override
    def process_result_value(self, value: JsonValue, dialect: Dialect) -> SubscriptionDetail | None:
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


class WorkflowState(TanukiBase):
    __tablename__ = "workflow_state"

    workflow_id: Mapped[UUID] = mapped_column(primary_key=True)
    bot_id: Mapped[UUID] = mapped_column(primary_key=True)
    name: Mapped[str] = mapped_column(String(100), primary_key=True)
    value: Mapped[str]
    revision: Mapped[int]


class WorkflowRevision(TanukiBase):
    __tablename__ = "workflow_revisions"

    id: Mapped[UUID] = mapped_column(primary_key=True, default=uuid7)
    workflow_id: Mapped[UUID] = mapped_column(index=True)
    family_id: Mapped[UUID] = mapped_column(index=True)
    bot_id: Mapped[UUID] = mapped_column(index=True)
    user_id: Mapped[UUID]
    visibility: Mapped[str | None]
    requests: Mapped[list[str]] = mapped_column(ARRAY(String))
    plan: Mapped[str]
    delegated: Mapped[bool]

    @property
    def goal(self) -> str:
        return "\n".join(self.requests)

    @property
    def workflow(self) -> WorkflowCreate:
        return WorkflowCreate.model_validate_json(self.plan)

    @property
    def automation(self) -> Automation:
        return Automation.from_plan(plan=self.workflow)
