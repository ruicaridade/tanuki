from typing import ClassVar, override
from uuid import UUID

from tanuki.plugins.github.schema import GithubCommentPost
from tanuki.schema.events.base import Event
from tanuki.schema.workflow import WorkflowReceipt, WorkflowResult, WorkflowWriteRequested


class GithubCommitCreated(Event):
    type: ClassVar[str] = "github.commit.created"
    trigger_fields: ClassVar[tuple[str, ...]] = ("repository", "branch", "sha", "url")

    bot_id: UUID
    connection_id: UUID
    repository: str
    branch: str
    sha: str
    url: str


class GithubPullRequestOpened(Event):
    type: ClassVar[str] = "github.pull_request.opened"
    trigger_fields: ClassVar[tuple[str, ...]] = ("repository", "number", "head", "base", "draft", "url")

    bot_id: UUID
    connection_id: UUID
    repository: str
    number: int
    head: str
    base: str
    draft: bool
    url: str


class GithubReviewSubmitted(Event):
    type: ClassVar[str] = "github.review.submitted"
    trigger_fields: ClassVar[tuple[str, ...]] = ("repository", "number", "state", "url")

    bot_id: UUID
    connection_id: UUID
    repository: str
    number: int
    review_id: int
    state: str
    url: str


class GithubCommentRequested(WorkflowWriteRequested):
    type: ClassVar[str] = "github.comment.requested"
    draft: GithubCommentPost


class GithubCommentCreated(WorkflowReceipt):
    type: ClassVar[str] = "github.comment.created"
    trigger_fields: ClassVar[tuple[str, ...]] = ("repository", "number", "url")

    connection_id: UUID
    repository: str
    number: int
    comment_id: int
    url: str

    @override
    def workflow_result(self) -> WorkflowResult:
        return WorkflowResult(
            text=self.url,
            data={
                "repository": self.repository,
                "number": self.number,
                "comment_id": self.comment_id,
                "url": self.url,
            },
        )
