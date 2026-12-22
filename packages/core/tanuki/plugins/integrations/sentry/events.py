from typing import ClassVar
from uuid import UUID

from tanuki.schema.base import Schema
from tanuki.schema.events.base import BotEvent
from tanuki.schema.workflow import WorkflowSignal


class SentryIssueReference(Schema):
    id: str
    short_id: str
    project: str
    url: str


class SentryIssueStatusChanged(BotEvent):
    type: ClassVar[str] = "sentry.issue_status.changed"
    trigger_fields: ClassVar[tuple[str, ...]] = (
        "organization",
        "issue.project",
        "issue.short_id",
        "issue.url",
        "status",
    )

    connection_id: UUID
    organization: str
    issue: SentryIssueReference
    status: str
    changed_by: UUID | None


class SentryIssueAssigned(BotEvent):
    type: ClassVar[str] = "sentry.issue.assigned"
    trigger_fields: ClassVar[tuple[str, ...]] = (
        "organization",
        "issue.project",
        "issue.short_id",
        "issue.url",
    )

    connection_id: UUID
    organization: str
    issue: SentryIssueReference
    assignee: str | None
    assigned_by: UUID | None


class SentryNoteAdded(BotEvent):
    type: ClassVar[str] = "sentry.note.added"
    trigger_fields: ClassVar[tuple[str, ...]] = (
        "organization",
        "issue.project",
        "issue.short_id",
        "issue.url",
    )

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
