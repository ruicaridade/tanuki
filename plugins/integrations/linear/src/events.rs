use tanuki::prelude::*;
use tanuki::schema::connection::BotConnectionVersion;
use tanuki::schema::workflow::WorkflowResult;

use crate::schema::{CommentCreate, CommentDetail};

#[event("linear.issue.created", is(BotEvent), trigger_fields(team, identifier, url))]
pub struct IssueCreated {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub issue_id: String,
    pub identifier: String,
    pub team: String,
    pub url: String,
}

#[event("linear.issue.updated", is(BotEvent), trigger_fields(team, identifier, url))]
pub struct IssueUpdated {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub issue_id: String,
    pub identifier: String,
    pub team: String,
    pub url: String,
    pub fields: Vec<String>,
}

#[event("linear.comment.requested", is(WriteRequested), starts_workflows = false)]
pub struct CommentRequested {
    pub binding: BotConnectionVersion,
    pub draft: CommentCreate,
}

#[event("linear.comment.created", is(BotEvent, WorkflowReceipt), trigger_fields(issue, url))]
pub struct CommentCreated {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub comment_id: String,
    pub issue: String,
    pub url: String,
}

impl WorkflowReceipt for CommentCreated {
    fn workflow_result(&self) -> Result<WorkflowResult> {
        WorkflowResult::text(&self.url)
            .with("comment_id", &self.comment_id)?
            .with("issue", &self.issue)?
            .with("url", &self.url)
    }
}

impl CommentCreated {
    pub fn new(bot_id: Uuid, connection_id: Uuid, comment: CommentDetail) -> Self {
        Self { bot_id, connection_id, comment_id: comment.id, issue: comment.issue, url: comment.url }
    }
}
