from typing import ClassVar
from uuid import UUID

from tanuki.schema.events.base import Event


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


class LinearCommentCreated(Event):
    type: ClassVar[str] = "linear.comment.created"
    trigger_fields: ClassVar[tuple[str, ...]] = ("issue", "url")

    bot_id: UUID
    connection_id: UUID
    comment_id: str
    issue: str
    url: str
