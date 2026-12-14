from typing import ClassVar, override
from uuid import UUID

from tanuki.plugins.linear.schema import LinearCommentCreate
from tanuki.schema.events.base import Event
from tanuki.schema.workflow import WorkflowReceipt, WorkflowResult, WorkflowWriteRequested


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


class LinearCommentCreated(WorkflowReceipt):
    type: ClassVar[str] = "linear.comment.created"
    trigger_fields: ClassVar[tuple[str, ...]] = ("issue", "url")

    connection_id: UUID
    comment_id: str
    issue: str
    url: str

    @override
    def workflow_result(self) -> WorkflowResult:
        return WorkflowResult(
            text=self.url, data={"issue": self.issue, "comment_id": self.comment_id, "url": self.url}
        )
