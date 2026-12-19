from typing import ClassVar
from uuid import UUID

from tanuki.plugins.integrations.sentry.events import (
    SentryIssueAssigned,
    SentryIssueReference,
    SentryIssueStatusChanged,
    SentryNoteAdded,
)
from tanuki.plugins.integrations.sentry.proto import SentryReadProtocol, SentryWriteProtocol
from tanuki.plugins.integrations.sentry.schema import (
    PLUGIN_NAME,
    SentryEventDetail,
    SentryEventListItem,
    SentryEventRead,
    SentryIssueAssign,
    SentryIssueDetail,
    SentryIssueEvents,
    SentryIssueListItem,
    SentryIssueRead,
    SentryIssueSearch,
    SentryIssueStatusUpdate,
    SentryNoteCreate,
    SentryNoteDetail,
    SentryProjectListItem,
)
from tanuki.tools.base import Tool, ToolContext, tool


class SentryReadTool(Tool):
    external_write = False
    plugin: ClassVar[str] = PLUGIN_NAME

    def __init__(self, service: SentryReadProtocol) -> None:
        self.service = service

    @tool("List the Sentry projects you can see.")
    async def list_sentry_projects(self) -> list[SentryProjectListItem]:
        return await self.service.list_projects()

    @tool(
        "Search Sentry issues with Sentry's query syntax, as is:unresolved level:error "
        "or a message fragment. Returns issues with their short ids and links."
    )
    async def search_sentry_issues(self, search: SentryIssueSearch) -> list[SentryIssueListItem]:
        return await self.service.search_issues(search=search)

    @tool(
        "Read a Sentry issue with one of its events: stack trace with in-app source lines, tags, "
        "release, environment and the latest breadcrumbs."
    )
    async def read_sentry_issue(self, read: SentryIssueRead) -> SentryIssueDetail:
        return await self.service.read_issue(read=read)

    @tool("List a Sentry issue's recent events, newest first.")
    async def list_sentry_issue_events(self, request: SentryIssueEvents) -> list[SentryEventListItem]:
        return await self.service.list_issue_events(request=request)

    @tool("Read one Sentry event by project and event id, trimmed like read_sentry_issue.")
    async def read_sentry_event(self, read: SentryEventRead) -> SentryEventDetail:
        return await self.service.read_event(read=read)


class SentryWriteTool(Tool):
    plugin: ClassVar[str] = PLUGIN_NAME

    def __init__(self, service: SentryWriteProtocol, connection_id: UUID, organization: str) -> None:
        self.service = service
        self.connection_id = connection_id
        self.organization = organization

    @tool(
        "Resolve, unresolve or ignore a Sentry issue. Ignored issues come back if they escalate. "
        "Change an issue only when someone asks."
    )
    async def set_sentry_issue_status(
        self, update: SentryIssueStatusUpdate, context: ToolContext
    ) -> SentryIssueListItem:
        issue = await self.service.update_status(update=update)

        await context.events.emit(
            event=SentryIssueStatusChanged(
                bot_id=context.bot.id,
                connection_id=self.connection_id,
                organization=self.organization,
                issue=_reference(issue=issue),
                status=update.status.value,
                changed_by=context.initiator_user_id,
            )
        )
        return issue

    @tool(
        "Assign a Sentry issue to a member or team, or unassign it. Change an issue only when someone asks."
    )
    async def assign_sentry_issue(
        self, assignment: SentryIssueAssign, context: ToolContext
    ) -> SentryIssueListItem:
        issue = await self.service.assign(assignment=assignment)

        await context.events.emit(
            event=SentryIssueAssigned(
                bot_id=context.bot.id,
                connection_id=self.connection_id,
                organization=self.organization,
                issue=_reference(issue=issue),
                assignee=assignment.assignee,
                assigned_by=context.initiator_user_id,
            )
        )
        return issue

    @tool("Add a note to a Sentry issue's activity. Post only when someone asks.")
    async def add_sentry_note(self, note: SentryNoteCreate, context: ToolContext) -> SentryNoteDetail:
        created = await self.service.add_note(note=note)

        await context.events.emit(
            event=SentryNoteAdded(
                key=f"{SentryNoteAdded.type}:{self.connection_id}:{created.id}",
                bot_id=context.bot.id,
                connection_id=self.connection_id,
                organization=self.organization,
                issue=_reference(issue=created.issue),
                note_id=created.id,
                added_by=context.initiator_user_id,
            )
        )
        return created


def _reference(issue: SentryIssueListItem) -> SentryIssueReference:
    return SentryIssueReference(id=issue.id, short_id=issue.short_id, project=issue.project, url=issue.url)
