from abc import abstractmethod
from typing import Protocol
from uuid import UUID

from tanuki.lib.plugin import ResourceFact
from tanuki.plugins.integrations.linear.schema import (
    LinearAuthor,
    LinearCommentCreate,
    LinearCommentDetail,
    LinearIssueCreate,
    LinearIssueDetail,
    LinearIssuePatch,
)


class LinearIssuesProtocol(Protocol):
    @abstractmethod
    async def issue_team(self, reference: str) -> ResourceFact: ...

    @abstractmethod
    async def create_issue(
        self, draft: LinearIssueCreate, author: LinearAuthor, operation_id: UUID | None
    ) -> LinearIssueDetail: ...

    @abstractmethod
    async def update_issue(self, changes: LinearIssuePatch) -> LinearIssueDetail: ...

    @abstractmethod
    async def comment(
        self, draft: LinearCommentCreate, author: LinearAuthor, operation_id: UUID | None
    ) -> LinearCommentDetail: ...
