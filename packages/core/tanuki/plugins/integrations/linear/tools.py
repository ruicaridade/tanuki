from typing import ClassVar
from uuid import UUID

from tanuki.plugins.integrations.linear.events import (
    LinearCommentCreated,
    LinearIssueCreated,
    LinearIssueUpdated,
)
from tanuki.plugins.integrations.linear.proto import LinearIssuesProtocol
from tanuki.plugins.integrations.linear.schema import (
    PLUGIN_NAME,
    LinearAuthor,
    LinearCommentCreate,
    LinearCommentDetail,
    LinearIssueCreate,
    LinearIssueDetail,
    LinearIssuePatch,
)
from tanuki.tools.base import Tool, ToolContext, tool


class LinearTool(Tool):
    plugin: ClassVar[str] = PLUGIN_NAME

    def __init__(self, issues: LinearIssuesProtocol, author: LinearAuthor, connection_id: UUID) -> None:
        self.issues = issues
        self.author = author
        self.connection_id = connection_id

    @tool("Create a Linear issue in a team, posted as you. Returns its identifier and URL.")
    async def create_linear_issue(self, draft: LinearIssueCreate, context: ToolContext) -> LinearIssueDetail:
        issue = await self.issues.create_issue(
            draft=draft, author=self.author, operation_id=context.operation_id
        )

        await context.events.emit(
            event=LinearIssueCreated(
                bot_id=context.bot.id,
                connection_id=self.connection_id,
                issue_id=issue.id,
                identifier=issue.identifier,
                team=issue.team,
                url=issue.url,
            )
        )
        return issue

    @tool(
        "Change a Linear issue's title, description, state, assignee, priority or labels. "
        "Only the fields you pass change."
    )
    async def update_linear_issue(self, changes: LinearIssuePatch, context: ToolContext) -> LinearIssueDetail:
        issue = await self.issues.update_issue(changes=changes)

        if not changes.changed():
            return issue

        await context.events.emit(
            event=LinearIssueUpdated(
                bot_id=context.bot.id,
                connection_id=self.connection_id,
                issue_id=issue.id,
                identifier=issue.identifier,
                team=issue.team,
                url=issue.url,
                fields=changes.changed(),
            )
        )
        return issue

    @tool("Comment on a Linear issue, posted as you. Returns the comment's URL.")
    async def comment_on_linear_issue(
        self, draft: LinearCommentCreate, context: ToolContext
    ) -> LinearCommentDetail:
        comment = await self.issues.comment(
            draft=draft, author=self.author, operation_id=context.operation_id
        )

        await context.events.emit(
            event=LinearCommentCreated(
                bot_id=context.bot.id,
                connection_id=self.connection_id,
                comment_id=comment.id,
                issue=comment.issue,
                url=comment.url,
            )
        )
        return comment
