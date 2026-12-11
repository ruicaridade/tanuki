from typing import ClassVar
from uuid import UUID

from tanuki.schema.events.base import Event


class LinearIssueCreated(Event):
    type: ClassVar[str] = "linear.issue.created"

    bot_id: UUID
    connection_id: UUID
    issue_id: str
    identifier: str
    team: str
    url: str


class LinearIssueUpdated(Event):
    type: ClassVar[str] = "linear.issue.updated"

    bot_id: UUID
    connection_id: UUID
    issue_id: str
    identifier: str
    team: str
    url: str
    fields: list[str]


class LinearCommentCreated(Event):
    type: ClassVar[str] = "linear.comment.created"

    bot_id: UUID
    connection_id: UUID
    comment_id: str
    issue: str
    url: str
