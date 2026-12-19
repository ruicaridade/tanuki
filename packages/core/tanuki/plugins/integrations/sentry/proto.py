from abc import abstractmethod
from typing import Protocol

from tanuki.plugins.integrations.sentry.schema import (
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


class SentryReadProtocol(Protocol):
    @abstractmethod
    async def list_projects(self) -> list[SentryProjectListItem]: ...

    @abstractmethod
    async def search_issues(self, search: SentryIssueSearch) -> list[SentryIssueListItem]: ...

    @abstractmethod
    async def read_issue(self, read: SentryIssueRead) -> SentryIssueDetail: ...

    @abstractmethod
    async def list_issue_events(self, request: SentryIssueEvents) -> list[SentryEventListItem]: ...

    @abstractmethod
    async def read_event(self, read: SentryEventRead) -> SentryEventDetail: ...


class SentryWriteProtocol(Protocol):
    @abstractmethod
    async def update_status(self, update: SentryIssueStatusUpdate) -> SentryIssueListItem: ...

    @abstractmethod
    async def assign(self, assignment: SentryIssueAssign) -> SentryIssueListItem: ...

    @abstractmethod
    async def add_note(self, note: SentryNoteCreate) -> SentryNoteDetail: ...
