from dataclasses import dataclass
from urllib.parse import urlsplit
from uuid import UUID

from mcp.types import TextContent

from tanuki.plugins.integrations.github.events import (
    GithubCommentCreated,
    GithubPullRequestOpened,
    GithubReviewSubmitted,
)
from tanuki.plugins.integrations.github.schema import (
    GithubCommentInput,
    GithubMutationResult,
    GithubPullRequestOpen,
    GithubPullRequestReview,
)
from tanuki.schema.connection import JsonObject
from tanuki.schema.mcp import McpResult


def mutation(result: McpResult) -> GithubMutationResult:
    if result.structured_content is not None:
        return GithubMutationResult.model_validate(result.structured_content)
    for block in result.content:
        if isinstance(block, TextContent):
            return GithubMutationResult.model_validate_json(block.text)
    raise ValueError("Missing GitHub receipt")


@dataclass(frozen=True, kw_only=True)
class GithubReceipts:
    bot_id: UUID
    connection_id: UUID
    web_url: str

    def comment(self, arguments: JsonObject, result: McpResult) -> GithubCommentCreated:
        request = GithubCommentInput.model_validate(arguments)
        created = mutation(result=result)
        return GithubCommentCreated(
            bot_id=self.bot_id,
            connection_id=self.connection_id,
            repository=f"{request.owner}/{request.repo}",
            number=request.issue_number,
            comment_id=created.id,
            url=created.url,
        )

    def opened(self, arguments: JsonObject, result: McpResult) -> GithubPullRequestOpened:
        request = GithubPullRequestOpen.model_validate(arguments)
        opened = mutation(result=result)
        number = int(urlsplit(opened.url).path.rstrip("/").split("/")[-1])
        return GithubPullRequestOpened(
            bot_id=self.bot_id,
            connection_id=self.connection_id,
            repository=f"{request.owner}/{request.repo}",
            number=number,
            head=request.head,
            base=request.base,
            draft=request.draft,
            url=opened.url,
        )

    def reviewed(self, arguments: JsonObject, result: McpResult) -> GithubReviewSubmitted:
        request = GithubPullRequestReview.model_validate(arguments)
        repository = f"{request.owner}/{request.repo}"
        states = {"APPROVE": "APPROVED", "REQUEST_CHANGES": "CHANGES_REQUESTED", "COMMENT": "COMMENTED"}
        return GithubReviewSubmitted(
            bot_id=self.bot_id,
            connection_id=self.connection_id,
            repository=repository,
            number=request.number,
            state=states[request.event],
            url=f"{self.web_url}/{repository}/pull/{request.number}",
        )
