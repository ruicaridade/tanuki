from typing import ClassVar
from uuid import UUID

from tanuki.schema.events.base import Event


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


class GithubCommentCreated(Event):
    type: ClassVar[str] = "github.comment.created"
    trigger_fields: ClassVar[tuple[str, ...]] = ("repository", "number", "url")

    bot_id: UUID
    connection_id: UUID
    repository: str
    number: int
    comment_id: int
    url: str
