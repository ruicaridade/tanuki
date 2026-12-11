from typing import ClassVar
from uuid import UUID

from tanuki.schema.base import Schema
from tanuki.schema.events.base import Event


class SentryIssueReference(Schema):
    id: str
    short_id: str
    project: str
    url: str


class SentryIssueStatusChanged(Event):
    type: ClassVar[str] = "sentry.issue_status.changed"

    bot_id: UUID
    connection_id: UUID
    organization: str
    issue: SentryIssueReference
    status: str
    changed_by: UUID | None


class SentryIssueAssigned(Event):
    type: ClassVar[str] = "sentry.issue.assigned"

    bot_id: UUID
    connection_id: UUID
    organization: str
    issue: SentryIssueReference
    assignee: str | None
    assigned_by: UUID | None


class SentryNoteAdded(Event):
    type: ClassVar[str] = "sentry.note.added"

    bot_id: UUID
    connection_id: UUID
    organization: str
    issue: SentryIssueReference
    note_id: str
    added_by: UUID | None
