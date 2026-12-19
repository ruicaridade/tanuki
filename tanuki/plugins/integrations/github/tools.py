from typing import ClassVar

from tanuki.plugins.integrations.github.proto import GithubCloneProtocol, GithubWriteProtocol
from tanuki.plugins.integrations.github.schema import (
    PLUGIN_NAME,
    GithubCloneDetail,
    GithubCloneRequest,
    GithubCommentDetail,
    GithubCommentPost,
    GithubCommitChanges,
    GithubCommitDetail,
    GithubPullRequestDetail,
    GithubPullRequestOpen,
    GithubPullRequestReview,
    GithubReviewDetail,
)
from tanuki.tools.base import Tool, ToolContext, tool


class GithubTool(Tool):
    plugin: ClassVar[str] = PLUGIN_NAME

    def __init__(self, service: GithubWriteProtocol) -> None:
        self.service = service

    @tool(
        "Commit files from your copy of a repository to one of your branches, creating the branch from "
        "base if it doesn't exist. Returns the commit's URL."
    )
    async def github_commit_changes(
        self, changes: GithubCommitChanges, context: ToolContext
    ) -> GithubCommitDetail:
        return await self.service.commit(changes=changes, workspace=context.workspace)

    @tool("Open a pull request from one of your branches. Returns its URL.")
    async def github_open_pull_request(self, request: GithubPullRequestOpen) -> GithubPullRequestDetail:
        return await self.service.open_pull_request(request=request)

    @tool("Review a pull request, with an optional summary and inline comments. Returns the review's URL.")
    async def github_review_pull_request(self, review: GithubPullRequestReview) -> GithubReviewDetail:
        return await self.service.review(request=review)

    @tool("Comment on an issue or pull request. Returns the comment's URL.")
    async def github_comment(self, comment: GithubCommentPost) -> GithubCommentDetail:
        return await self.service.comment(request=comment)


class GithubCloneTool(Tool):
    plugin: ClassVar[str] = PLUGIN_NAME

    def __init__(self, service: GithubCloneProtocol) -> None:
        self.service = service

    @tool(
        "Get the shell command that clones a repository into your workspace, read-only. Name the branch "
        "you mean to commit to when it already exists, so your commits go on top of it. Every call "
        "clones into a new directory; commit from the directory it returns."
    )
    async def github_prepare_clone(self, request: GithubCloneRequest) -> GithubCloneDetail:
        return self.service.clone(repository=request.repository, branch=request.branch)
