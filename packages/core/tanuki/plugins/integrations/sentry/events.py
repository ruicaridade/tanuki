from typing import ClassVar
from uuid import UUID

from tanuki.schema.base import Schema
from tanuki.schema.events.base import Event
from tanuki.schema.workflow import WorkflowSignal


class SentryIssueReference(Schema):
    id: str
    short_id: str
    project: str
    url: str


class SentryIssueStatusChanged(Event):
    type: ClassVar[str] = "sentry.issue_status.changed"
    trigger_fields: ClassVar[tuple[str, ...]] = (
        "organization",
        "issue.project",
        "issue.short_id",
        "issue.url",
        "status",
    )

    bot_id: UUID
    connection_id: UUID
    organization: str
    issue: SentryIssueReference
    status: str
    changed_by: UUID | None


class SentryIssueAssigned(Event):
    type: ClassVar[str] = "sentry.issue.assigned"
    trigger_fields: ClassVar[tuple[str, ...]] = (
        "organization",
        "issue.project",
        "issue.short_id",
        "issue.url",
    )

    bot_id: UUID
    connection_id: UUID
    organization: str
    issue: SentryIssueReference
    assignee: str | None
    assigned_by: UUID | None


class SentryNoteAdded(Event):
    type: ClassVar[str] = "sentry.note.added"
    trigger_fields: ClassVar[tuple[str, ...]] = (
        "organization",
        "issue.project",
        "issue.short_id",
        "issue.url",
    )

    bot_id: UUID
    connection_id: UUID
    organization: str
    issue: SentryIssueReference
    note_id: str
    added_by: UUID | None


class SentryIssueRegressed(WorkflowSignal):
    type: ClassVar[str] = "sentry.issue.regressed"
    trigger_fields: ClassVar[tuple[str, ...]] = ("organization", "project", "environment", "issue_id")
    organization: str
    project: str
    environment: str | None
    issue_id: str
    transition_id: str
