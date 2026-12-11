from abc import abstractmethod
from typing import Protocol

from tanuki.plugins.linear.schema import (
    LinearAuthor,
    LinearCommentCreate,
    LinearCommentDetail,
    LinearIssueCreate,
    LinearIssueDetail,
    LinearIssuePatch,
)


class LinearIssuesProtocol(Protocol):
    @abstractmethod
    async def create_issue(self, draft: LinearIssueCreate, author: LinearAuthor) -> LinearIssueDetail: ...

    @abstractmethod
    async def update_issue(self, changes: LinearIssuePatch) -> LinearIssueDetail: ...

    @abstractmethod
    async def comment(self, draft: LinearCommentCreate, author: LinearAuthor) -> LinearCommentDetail: ...
