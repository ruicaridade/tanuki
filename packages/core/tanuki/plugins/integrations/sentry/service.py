from collections.abc import Sequence
from typing import override

import httpx2
from pydantic import JsonValue, TypeAdapter, ValidationError

from tanuki.plugin.turn import ResourceFact
from tanuki.plugins.integrations.sentry.api import (
    SentryApiActor,
    SentryApiBreadcrumb,
    SentryApiBreadcrumbsEntry,
    SentryApiEvent,
    SentryApiEventListItem,
    SentryApiExceptionEntry,
    SentryApiExceptionValue,
    SentryApiFrame,
    SentryApiIssue,
    SentryApiIssueUpdate,
    SentryApiMessageEntry,
    SentryApiProject,
    SentryApiRequestEntry,
    SentryApiSchema,
    SentryApiTag,
    SentryApiThreadsEntry,
)
from tanuki.plugins.integrations.sentry.client import SentryClient
from tanuki.plugins.integrations.sentry.errors import (
    SentryIssueUnavailableError,
    SentryProjectNotAllowedError,
    SentryRequestError,
)
from tanuki.plugins.integrations.sentry.proto import SentryReadProtocol, SentryWriteProtocol
from tanuki.plugins.integrations.sentry.schema import (
    SentryBreadcrumb,
    SentryEventDetail,
    SentryEventListItem,
    SentryEventRead,
    SentryException,
    SentryFrame,
    SentryIssueAssign,
    SentryIssueDetail,
    SentryIssueEvents,
    SentryIssueId,
    SentryIssueListItem,
    SentryIssueRead,
    SentryIssueSearch,
    SentryIssueStatus,
    SentryIssueStatusUpdate,
    SentryNoteCreate,
    SentryNoteDetail,
    SentryProjectListItem,
    SentryRequest,
    SentryThread,
)

ISSUE_REFERENCE = TypeAdapter(SentryIssueId)
JSON: TypeAdapter[JsonValue] = TypeAdapter(JsonValue)
EXCEPTION_LIMIT = 5
FRAME_LIMIT = 30
BREADCRUMB_LIMIT = 20
TAG_LIMIT = 40
TEXT_LIMIT = 2000
LINE_LIMIT = 300
SUBSTATUS = {
    SentryIssueStatus.RESOLVED: None,
    SentryIssueStatus.UNRESOLVED: "ongoing",
    SentryIssueStatus.IGNORED: "archived_until_escalating",
}
UNASSIGNED = ""
NOT_FOUND = 404


class SentryService(SentryReadProtocol, SentryWriteProtocol):
    def __init__(self, client: SentryClient, projects: Sequence[str]) -> None:
        self.client = client
        self.allowed = frozenset(projects)
        self.projects: list[SentryApiProject] | None = None
        self.resolved: dict[str, SentryApiIssue] = {}

    @override
    async def list_projects(self) -> list[SentryProjectListItem]:
        return [
            SentryProjectListItem(slug=project.slug, name=project.name, platform=project.platform)
            for project in await self._visible_projects()
        ]

    @override
    async def search_issues(self, search: SentryIssueSearch) -> list[SentryIssueListItem]:
        project_ids: list[str] = []

        if search.project is not None:
            self._require(project=search.project)

        if search.project is not None or self.allowed:
            project_ids = [
                project.id
                for project in await self._visible_projects()
                if search.project is None or project.slug == search.project
            ]

            if not project_ids:
                return []

        issues = await self.client.list_issues(
            query=search.query,
            project_ids=project_ids,
            environment=search.environment,
            period=search.period,
            sort=search.sort,
            limit=search.limit,
        )
        return [
            _issue(issue=issue)
            for issue in issues
            if self._visible(project=issue.project.slug)
            and (search.project is None or issue.project.slug == search.project)
        ]

    @override
    async def read_issue(self, read: SentryIssueRead) -> SentryIssueDetail:
        issue = await self._issue(issue=read.issue)

        try:
            event = await self.client.get_issue_event(issue_id=issue.id, choice=read.event)
        except SentryRequestError as error:
            if error.status_code != NOT_FOUND:
                raise

            return SentryIssueDetail(issue=_issue(issue=issue), event=None)

        return SentryIssueDetail(
            issue=_issue(issue=issue), event=_event(event=event, project=issue.project.slug)
        )

    @override
    async def list_issue_events(self, request: SentryIssueEvents) -> list[SentryEventListItem]:
        issue = await self._issue(issue=request.issue)
        events = await self.client.list_issue_events(
            issue_id=issue.id, period=request.period, limit=request.limit
        )
        return [_event_list_item(event=event) for event in events]

    @override
    async def read_event(self, read: SentryEventRead) -> SentryEventDetail:
        if read.project not in {project.slug for project in await self._visible_projects()}:
            raise SentryProjectNotAllowedError(project=read.project)

        event = await self.client.get_event(project=read.project, event_id=read.event_id.lower())
        return _event(event=event, project=read.project)

    async def issue_project(self, reference: str) -> ResourceFact:
        issue = await self.client.get_issue(issue=ISSUE_REFERENCE.validate_python(reference))
        self.resolved[issue.id] = issue
        return ResourceFact(identity=issue.id, scope=issue.project.slug)

    @override
    async def update_status(self, update: SentryIssueStatusUpdate) -> SentryIssueListItem:
        issue = self.resolved[update.issue]

        await self.client.update_issue(
            issue_id=issue.id,
            update=SentryApiIssueUpdate(status=update.status.value, substatus=SUBSTATUS[update.status]),
        )
        return await self._refreshed(
            issue=issue,
            fallback=issue.model_copy(
                update={"status": update.status.value, "substatus": SUBSTATUS[update.status]}
            ),
        )

    @override
    async def assign(self, assignment: SentryIssueAssign) -> SentryIssueListItem:
        issue = self.resolved[assignment.issue]

        await self.client.update_issue(
            issue_id=issue.id,
            update=SentryApiIssueUpdate(assigned_to=assignment.assignee or UNASSIGNED),
        )
        return await self._refreshed(
            issue=issue,
            fallback=issue.model_copy(
                update={
                    "assigned_to": None
                    if assignment.assignee is None
                    else SentryApiActor(name=assignment.assignee)
                }
            ),
        )

    @override
    async def add_note(self, note: SentryNoteCreate) -> SentryNoteDetail:
        issue = self.resolved[note.issue]

        created = await self.client.create_note(issue_id=issue.id, text=note.text)
        return SentryNoteDetail(id=created.id, issue=_issue(issue=issue))

    async def _refreshed(self, issue: SentryApiIssue, fallback: SentryApiIssue) -> SentryIssueListItem:
        try:
            return _issue(issue=await self.client.get_issue(issue=issue.id))
        except SentryRequestError:
            return _issue(issue=fallback)

    async def _issue(self, issue: str) -> SentryApiIssue:
        try:
            found = await self.client.get_issue(issue=issue)
        except SentryRequestError as error:
            if error.status_code == httpx2.codes.NOT_FOUND:
                raise SentryIssueUnavailableError(issue=issue) from error

            raise

        if not self._visible(project=found.project.slug):
            raise SentryIssueUnavailableError(issue=issue)

        return found

    async def _visible_projects(self) -> list[SentryApiProject]:
        if self.projects is None:
            self.projects = await self.client.list_projects()

        return [project for project in self.projects if self._visible(project=project.slug)]

    def _visible(self, project: str) -> bool:
        return not self.allowed or project in self.allowed

    def _require(self, project: str) -> None:
        if not self._visible(project=project):
            raise SentryProjectNotAllowedError(project=project)


def _issue(issue: SentryApiIssue) -> SentryIssueListItem:
    return SentryIssueListItem(
        id=issue.id,
        short_id=issue.short_id or issue.id,
        title=_clip(text=issue.title, limit=LINE_LIMIT) or "",
        culprit=_clip(text=issue.culprit, limit=LINE_LIMIT),
        substatus=issue.substatus,
        status=issue.status if issue.substatus is None else f"{issue.status} ({issue.substatus})",
        level=issue.level,
        project=issue.project.slug,
        events=issue.count,
        users=issue.user_count,
        first_seen=issue.first_seen,
        last_seen=issue.last_seen,
        assigned_to=_actor(actor=issue.assigned_to),
        url=issue.permalink,
    )


def _actor(actor: SentryApiActor | None) -> str | None:
    if actor is None:
        return None

    label = actor.name or actor.email or actor.id
    if label is None or actor.type is None:
        return label

    return f"{actor.type}: {label}"


def _event(event: SentryApiEvent, project: str) -> SentryEventDetail:
    tags = _tags(tags=event.tags)
    exceptions = [
        _exception(value=value)
        for entry in _entries(event=event, kind="exception", model=SentryApiExceptionEntry)
        for value in entry.values
    ]
    retained = exceptions[-EXCEPTION_LIMIT:]
    breadcrumbs = [
        crumb
        for entry in _entries(event=event, kind="breadcrumbs", model=SentryApiBreadcrumbsEntry)
        for crumb in entry.values
    ]
    requests = _entries(event=event, kind="request", model=SentryApiRequestEntry)
    messages = _entries(event=event, kind="message", model=SentryApiMessageEntry)
    message = _first_text(
        texts=[event.message, *(text for entry in messages for text in (entry.formatted, entry.message))]
    )

    return SentryEventDetail(
        event_id=event.event_id,
        issue_id=event.group_id,
        project=project,
        title=_clip(text=event.title, limit=LINE_LIMIT) or "",
        message=_clip(text=message, limit=TEXT_LIMIT),
        platform=event.platform,
        occurred_at=event.date_created,
        release=event.release.version if event.release is not None else tags.get("release"),
        environment=tags.get("environment"),
        tags=dict(list(tags.items())[:TAG_LIMIT]),
        exceptions=retained,
        thread=None
        if any(exception.frames for exception in retained)
        else _thread(threads=_entries(event=event, kind="threads", model=SentryApiThreadsEntry)),
        request=next(
            (
                SentryRequest(method=request.method, url=_clip(text=request.url, limit=LINE_LIMIT))
                for request in requests
            ),
            None,
        ),
        breadcrumbs=[_breadcrumb(crumb=crumb) for crumb in breadcrumbs[-BREADCRUMB_LIMIT:]],
        omitted_breadcrumbs=max(len(breadcrumbs) - BREADCRUMB_LIMIT, 0),
    )


def _entries[Entry: SentryApiSchema](event: SentryApiEvent, kind: str, model: type[Entry]) -> list[Entry]:
    parsed: list[Entry] = []

    for entry in event.entries:
        if entry.type != kind:
            continue

        try:
            parsed.append(model.model_validate(entry.data))
        except ValidationError:
            continue

    return parsed


def _exception(value: SentryApiExceptionValue) -> SentryException:
    frames = [] if value.stacktrace is None else value.stacktrace.frames
    kept = _frames(frames=frames)

    return SentryException(
        type=value.type,
        value=_clip(text=value.value, limit=TEXT_LIMIT),
        handled=None if value.mechanism is None else value.mechanism.handled,
        frames=[_frame(frame=frame) for frame in kept],
        omitted_frames=len(frames) - len(kept),
    )


def _thread(threads: list[SentryApiThreadsEntry]) -> SentryThread | None:
    stacked = [thread for entry in threads for thread in entry.values if thread.stacktrace is not None]
    chosen = next(
        (thread for thread in stacked if thread.crashed is True),
        next((thread for thread in stacked if thread.current is True), next(iter(stacked), None)),
    )

    if chosen is None or chosen.stacktrace is None:
        return None

    frames = chosen.stacktrace.frames
    kept = _frames(frames=frames)
    return SentryThread(
        name=chosen.name,
        frames=[_frame(frame=frame) for frame in kept],
        omitted_frames=len(frames) - len(kept),
    )


def _frames(frames: list[SentryApiFrame]) -> list[SentryApiFrame]:
    if len(frames) <= FRAME_LIMIT:
        return frames

    innermost = len(frames) - 1
    preferred = [index for index, frame in enumerate(frames) if frame.in_app is True or index == innermost]
    chosen = set(preferred[-FRAME_LIMIT:])
    nearest = sorted(range(len(frames)), key=lambda index: (index in chosen, innermost - index))

    for index in nearest:
        if len(chosen) >= FRAME_LIMIT:
            break

        chosen.add(index)

    return [frames[index] for index in sorted(chosen)]


def _frame(frame: SentryApiFrame) -> SentryFrame:
    in_app = frame.in_app is True

    return SentryFrame(
        location=frame.filename or frame.module or frame.abs_path or "<unknown>",
        function=frame.function,
        line=frame.line,
        in_app=in_app,
        context=[
            _clip(text=f"{'>' if number == frame.line else ' '}{number:>5} {code or ''}", limit=LINE_LIMIT)
            or ""
            for number, code in frame.context
        ]
        if in_app
        else [],
    )


def _breadcrumb(crumb: SentryApiBreadcrumb) -> SentryBreadcrumb:
    return SentryBreadcrumb(
        timestamp=crumb.timestamp,
        category=crumb.category,
        level=crumb.level,
        message=_clip(text=crumb.message, limit=LINE_LIMIT),
        data=None
        if crumb.data is None
        else _clip(text=JSON.dump_json(crumb.data).decode(), limit=LINE_LIMIT),
    )


def _event_list_item(event: SentryApiEventListItem) -> SentryEventListItem:
    tags = _tags(tags=event.tags)

    return SentryEventListItem(
        event_id=event.event_id,
        occurred_at=event.date_created,
        message=_clip(text=event.message or event.title, limit=LINE_LIMIT),
        release=tags.get("release"),
        environment=tags.get("environment"),
    )


def _tags(tags: list[SentryApiTag]) -> dict[str, str]:
    return {tag.key: _clip(text=tag.value, limit=LINE_LIMIT) or "" for tag in tags}


def _first_text(texts: list[str | None]) -> str | None:
    return next((text for text in texts if text is not None and text != ""), None)


def _clip(text: str | None, limit: int) -> str | None:
    if text is None or len(text) <= limit:
        return text

    return f"{text[: limit - 1]}…"
