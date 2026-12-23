use tanuki::prelude::*;

use crate::events::{CommentCreated, IssueCreated, IssueUpdated};
use crate::issues::LinearIssues;
use crate::schema::{CommentCreate, CommentDetail, IssueCreate, IssueDetail, IssuePatch};

pub struct LinearTool {
    issues: Arc<LinearIssues>,
}

#[tools("linear")]
impl LinearTool {
    pub fn new(issues: Arc<LinearIssues>) -> Self {
        Self { issues }
    }

    #[tool("Create a Linear issue in a team, posted as you. Returns its identifier and URL.")]
    async fn create_linear_issue(&self, context: &ToolContext, draft: IssueCreate) -> Result<IssueDetail> {
        let issue = self.issues.create(draft, context.operation_id).await?;
        let created = IssueCreated {
            bot_id: context.bot.id,
            connection_id: self.issues.connection.id,
            issue_id: issue.id.clone(),
            identifier: issue.identifier.clone(),
            team: issue.team.clone(),
            url: issue.url.clone(),
        };

        context.events.emit(created).await?;
        Ok(issue)
    }

    #[tool(
        "Change a Linear issue's title, description, state, assignee, priority or labels. \
        Only the fields you pass change."
    )]
    async fn update_linear_issue(&self, context: &ToolContext, changes: IssuePatch) -> Result<IssueDetail> {
        let fields = changes.changed();
        let issue = self.issues.update(changes).await?;

        if fields.is_empty() {
            return Ok(issue);
        }

        let updated = IssueUpdated {
            bot_id: context.bot.id,
            connection_id: self.issues.connection.id,
            issue_id: issue.id.clone(),
            identifier: issue.identifier.clone(),
            team: issue.team.clone(),
            url: issue.url.clone(),
            fields,
        };

        context.events.emit(updated).await?;
        Ok(issue)
    }

    #[tool("Comment on a Linear issue, posted as you. Returns the comment's URL.")]
    async fn comment_on_linear_issue(
        &self,
        context: &ToolContext,
        draft: CommentCreate,
    ) -> Result<CommentDetail> {
        let comment = self.issues.comment(draft, context.operation_id).await?;
        let created = CommentCreated::new(context.bot.id, self.issues.connection.id, comment.clone());

        context.events.emit(created).await?;
        Ok(comment)
    }
}
