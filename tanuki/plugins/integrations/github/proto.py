from abc import abstractmethod
from typing import Protocol
from uuid import UUID

from tanuki.models.bot import Bot
from tanuki.plugins.integrations.github.schema import (
    GithubAppSetupDetail,
    GithubCloneDetail,
    GithubCommentDetail,
    GithubCommentPost,
    GithubCommitChanges,
    GithubCommitDetail,
    GithubPullRequestDetail,
    GithubPullRequestOpen,
    GithubPullRequestReview,
    GithubReviewDetail,
)
from tanuki.proto import WorkspaceFiles


class GithubWriteProtocol(Protocol):
    @abstractmethod
    async def commit(
        self, changes: GithubCommitChanges, workspace: WorkspaceFiles | None
    ) -> GithubCommitDetail: ...

    @abstractmethod
    async def open_pull_request(self, request: GithubPullRequestOpen) -> GithubPullRequestDetail: ...

    @abstractmethod
    async def review(self, request: GithubPullRequestReview) -> GithubReviewDetail: ...

    @abstractmethod
    async def comment(self, request: GithubCommentPost) -> GithubCommentDetail: ...


class GithubCloneProtocol(Protocol):
    @abstractmethod
    def clone(self, repository: str, branch: str | None) -> GithubCloneDetail: ...


class GithubSetupProtocol(Protocol):
    @abstractmethod
    async def manifest(self, bot: Bot, owner: str, personal: bool, user_id: UUID) -> GithubAppSetupDetail: ...

    @abstractmethod
    async def finish(self, state: str, code: str) -> str: ...
