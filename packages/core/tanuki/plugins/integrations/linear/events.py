from typing import Annotated, ClassVar
from uuid import UUID

from tanuki.plugins.integrations.linear.schema import LinearCommentCreate
from tanuki.schema.events.base import Event
from tanuki.schema.workflow import WorkflowField, WorkflowReceiptMixin, WorkflowWriteRequested


class LinearIssueCreated(Event):
    type: ClassVar[str] = "linear.issue.created"
    trigger_fields: ClassVar[tuple[str, ...]] = ("team", "identifier", "url")

    bot_id: UUID
    connection_id: UUID
    issue_id: str
    identifier: str
    team: str
    url: str


class LinearIssueUpdated(Event):
    type: ClassVar[str] = "linear.issue.updated"
    trigger_fields: ClassVar[tuple[str, ...]] = ("team", "identifier", "url")

    bot_id: UUID
    connection_id: UUID
    issue_id: str
    identifier: str
    team: str
    url: str
    fields: list[str]


class LinearCommentRequested(WorkflowWriteRequested):
    type: ClassVar[str] = "linear.comment.requested"
    draft: LinearCommentCreate


class LinearCommentCreated(Event, WorkflowReceiptMixin):
    type: ClassVar[str] = "linear.comment.created"
    trigger_fields: ClassVar[tuple[str, ...]] = ("issue", "url")

    connection_id: UUID
    comment_id: Annotated[str, WorkflowField.DATA]
    issue: Annotated[str, WorkflowField.DATA]
    url: Annotated[str, WorkflowField.TEXT]
