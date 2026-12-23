use tanuki::prelude::*;
use tanuki::schema::connection::BotConnectionVersion;
use tanuki::schema::workflow::WorkflowResult;

use crate::schema::CommentPost;

#[event("github.commit.created", is(BotEvent), trigger_fields(repository, branch, sha, url))]
pub struct CommitCreated {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub repository: String,
    pub branch: String,
    pub sha: String,
    pub url: String,
}

#[event(
    "github.pull_request.opened",
    is(BotEvent),
    trigger_fields(repository, number, head, base, draft, url)
)]
pub struct PullRequestOpened {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub repository: String,
    pub number: u64,
    pub head: String,
    pub base: String,
    pub draft: bool,
    pub url: String,
}

#[event("github.review.submitted", is(BotEvent), trigger_fields(repository, number, state, url))]
pub struct ReviewSubmitted {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub repository: String,
    pub number: u64,
    pub review_id: Option<u64>,
    pub state: String,
    pub url: String,
}

#[event("github.comment.requested", is(WriteRequested), starts_workflows = false)]
pub struct CommentRequested {
    pub binding: BotConnectionVersion,
    pub draft: CommentPost,
}

#[event("github.comment.created", is(BotEvent, WorkflowReceipt), trigger_fields(repository, number, url))]
pub struct CommentCreated {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub repository: String,
    pub number: u64,
    pub comment_id: u64,
    pub url: String,
}

impl WorkflowReceipt for CommentCreated {
    fn workflow_result(&self) -> Result<WorkflowResult> {
        WorkflowResult::text(&self.url)
            .with("repository", &self.repository)?
            .with("number", self.number)?
            .with("comment_id", self.comment_id)?
            .with("url", &self.url)
    }
}
