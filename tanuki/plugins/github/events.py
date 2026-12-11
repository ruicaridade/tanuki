from typing import ClassVar
from uuid import UUID

from tanuki.schema.events.base import Event


class GithubCommitCreated(Event):
    type: ClassVar[str] = "github.commit.created"

    bot_id: UUID
    connection_id: UUID
    repository: str
    branch: str
    sha: str
    url: str


class GithubPullRequestOpened(Event):
    type: ClassVar[str] = "github.pull_request.opened"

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

    bot_id: UUID
    connection_id: UUID
    repository: str
    number: int
    review_id: int
    state: str
    url: str


class GithubCommentCreated(Event):
    type: ClassVar[str] = "github.comment.created"

    bot_id: UUID
    connection_id: UUID
    repository: str
    number: int
    comment_id: int
    url: str
