from typing import Annotated, ClassVar
from uuid import UUID

from tanuki.plugins.integrations.github.schema import GithubCommentPost
from tanuki.schema.events.base import BotEvent, Event
from tanuki.schema.workflow import WorkflowField, WorkflowReceiptMixin, WorkflowWriteRequested


class GithubCommitCreated(BotEvent):
    type: ClassVar[str] = "github.commit.created"
    trigger_fields: ClassVar[tuple[str, ...]] = ("repository", "branch", "sha", "url")

    connection_id: UUID
    repository: str
    branch: str
    sha: str
    url: str


class GithubPullRequestOpened(BotEvent):
    type: ClassVar[str] = "github.pull_request.opened"
    trigger_fields: ClassVar[tuple[str, ...]] = ("repository", "number", "head", "base", "draft", "url")

    connection_id: UUID
    repository: str
    number: int
    head: str
    base: str
    draft: bool
    url: str


class GithubReviewSubmitted(BotEvent):
    type: ClassVar[str] = "github.review.submitted"
    trigger_fields: ClassVar[tuple[str, ...]] = ("repository", "number", "state", "url")

    connection_id: UUID
    repository: str
    number: int
    review_id: int | None = None
    state: str
    url: str


class GithubCommentRequested(WorkflowWriteRequested):
    type: ClassVar[str] = "github.comment.requested"
    draft: GithubCommentPost


class GithubCommentCreated(Event, WorkflowReceiptMixin):
    type: ClassVar[str] = "github.comment.created"
    trigger_fields: ClassVar[tuple[str, ...]] = ("repository", "number", "url")

    connection_id: UUID
    repository: Annotated[str, WorkflowField.DATA]
    number: Annotated[int, WorkflowField.DATA]
    comment_id: Annotated[int, WorkflowField.DATA]
    url: Annotated[str, WorkflowField.TEXT]
