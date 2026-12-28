use rmcp::model::{CallToolResult, ContentBlock, ResourceContents};
use serde_json::{Value, json};
use tanuki_plugin::{Refusal, Result, Tool, ToolAnswer, ToolCall, ToolImage, parse, tool};

use crate::account::{GithubAccount, TokenAccess};
use crate::client::GithubApi;
use crate::receipts;
use crate::schema::{
    BranchCreate, CommentInput, CommitChanges, JsonObject, PullRequestOpen, PullRequestReview, ReviewEvent,
    normalized,
};
use crate::settings::GithubSettings;
use crate::upstream::Upstream;
use crate::{READS, upstream_name};

pub const COMMENT: &str = "github_add_issue_comment";
pub const COMMIT: &str = "github_create_commit_on_branch";
pub const COMMENTED: &str = "github.comment.created";
const BRANCH: &str = "github_create_branch";
const PULL_REQUEST: &str = "github_create_pull_request";
const REVIEW: &str = "github_pull_request_review_write";
const SHOWN: [&str; 4] = ["image/gif", "image/jpeg", "image/png", "image/webp"];

pub fn list() -> Vec<Tool> {
    vec![
        tool::<CommentInput>(COMMENT, "Comment on an issue or pull request."),
        tool::<BranchCreate>(BRANCH, "Create a branch under the bot prefix."),
        tool::<CommitChanges>(
            COMMIT,
            "Call GitHub createCommitOnBranch with additions, deletions and the expected head SHA.",
        ),
        tool::<PullRequestOpen>(PULL_REQUEST, "Open a pull request from a bot branch."),
        tool::<PullRequestReview>(REVIEW, "Submit a review for a specific commit."),
    ]
}

pub struct GithubTools<'a> {
    pub api: &'a GithubApi,
    pub settings: &'a GithubSettings,
    pub account: &'a GithubAccount,
}

impl GithubTools<'_> {
    pub async fn call(&self, call: ToolCall) -> Result<ToolAnswer> {
        let arguments = self.allowed(&call.name, call.arguments).await?;

        match call.name.as_str() {
            COMMENT => self.comment(arguments).await,
            COMMIT => self.commit(arguments).await,
            BRANCH => answer(self.forward(TokenAccess::Write, BRANCH, arguments).await?),
            PULL_REQUEST => self.open_pull_request(arguments).await,
            REVIEW => self.review(arguments).await,
            name => answer(self.forward(TokenAccess::Read, name, arguments).await?),
        }
    }

    pub async fn allowed(&self, name: &str, mut arguments: JsonObject) -> Result<JsonObject> {
        let bot_settings = &self.account.assignment.bot_settings;

        let (arguments, further) = match name {
            COMMENT => (normalized::<CommentInput>(arguments)?.1, true),
            COMMIT => {
                let (changes, arguments) = normalized::<CommitChanges>(arguments)?;
                self.account.require(name, &arguments, self.account.owns(&changes.branch))?;

                let token =
                    self.api.token(self.account, &self.account.token_request(TokenAccess::Read)).await?;
                let default_branch = self.api.default_branch(token, &changes.owner, &changes.repo).await?;
                (arguments, default_branch != *changes.branch)
            }
            BRANCH => {
                let (draft, arguments) = normalized::<BranchCreate>(arguments)?;
                (arguments, self.account.owns(&draft.branch))
            }
            PULL_REQUEST => {
                if bot_settings.draft_only {
                    arguments.insert("draft".to_owned(), true.into());
                }

                let (draft, arguments) = normalized::<PullRequestOpen>(arguments)?;
                (arguments, self.account.owns(&draft.head))
            }
            REVIEW => {
                let (review, arguments) = normalized::<PullRequestReview>(arguments)?;
                let may_submit = match review.event {
                    ReviewEvent::Comment | ReviewEvent::RequestChanges => true,
                    ReviewEvent::Approve => bot_settings.approvals,
                };
                (arguments, may_submit)
            }
            _ if upstream_name(name).is_some_and(|tool| READS.contains(&tool)) => (arguments, true),
            _ => return Err(Refusal::refused(format!("no tool is named {name:?}"))),
        };

        self.account.require(name, &arguments, further)?;
        Ok(arguments)
    }

    pub async fn post_comment(&self, comment: &CommentInput) -> Result<(ToolAnswer, Value)> {
        let token = self.api.token(self.account, &self.account.token_request(TokenAccess::Write)).await?;
        let posted = self.api.comment(token, comment).await?;
        let event = json!({
            "repository": format!("{}/{}", comment.owner, comment.repo),
            "number": comment.issue_number,
            "comment_id": posted.id,
            "url": posted.html_url,
        });
        Ok((ToolAnswer::new(&json!({ "id": posted.id.to_string(), "url": posted.html_url }))?, event))
    }

    async fn comment(&self, arguments: JsonObject) -> Result<ToolAnswer> {
        let (answer, event) = self.post_comment(&parse(arguments.into())?).await?;
        Ok(answer.event(COMMENTED, event))
    }

    async fn commit(&self, arguments: JsonObject) -> Result<ToolAnswer> {
        let changes: CommitChanges = parse(arguments.into())?;
        let token = self.api.token(self.account, &self.account.token_request(TokenAccess::Write)).await?;
        let commit = self.api.commit(token, &changes).await?;
        let event = json!({
            "repository": format!("{}/{}", changes.owner, changes.repo),
            "branch": changes.branch,
            "sha": commit.oid,
            "url": commit.url,
        });
        Ok(ToolAnswer::new(&commit)?.event("github.commit.created", event))
    }

    async fn open_pull_request(&self, arguments: JsonObject) -> Result<ToolAnswer> {
        let draft: PullRequestOpen = parse(arguments.clone().into())?;
        let result = self.forward(TokenAccess::Write, PULL_REQUEST, arguments).await?;
        let event = receipts::opened(&draft, &result, self.settings.web())?;
        Ok(answer(result)?.event("github.pull_request.opened", event))
    }

    async fn review(&self, arguments: JsonObject) -> Result<ToolAnswer> {
        let review: PullRequestReview = parse(arguments.clone().into())?;
        let result = self.forward(TokenAccess::Write, REVIEW, arguments).await?;
        let event = receipts::reviewed(&review, self.settings.web());
        Ok(answer(result)?.event("github.review.submitted", event))
    }

    async fn forward(
        &self,
        access: TokenAccess,
        name: &str,
        arguments: JsonObject,
    ) -> Result<CallToolResult> {
        let tool = upstream_name(name).unwrap_or(name);
        let upstream = Upstream { api: self.api, settings: self.settings, account: self.account };
        let result = upstream.call(access, tool, arguments).await?;

        if result.is_error.unwrap_or_default() {
            return Err(Refusal::permanent(text(&result)));
        }

        Ok(result)
    }
}

fn answer(result: CallToolResult) -> Result<ToolAnswer> {
    match result.content.iter().find_map(image) {
        Some(image) => Ok(ToolAnswer::image(image)),
        None => ToolAnswer::new(&text(&result)),
    }
}

fn text(result: &CallToolResult) -> String {
    let blocks = result.content.iter().map(|block| match block.as_text() {
        Some(text) => text.text.clone(),
        None => json!(block).to_string(),
    });
    let text = blocks.collect::<Vec<_>>().join("\n");

    match &result.structured_content {
        Some(structured) if text.is_empty() => structured.to_string(),
        _ => text,
    }
}

fn image(block: &ContentBlock) -> Option<ToolImage> {
    let (data, media_type) = match block {
        ContentBlock::Image(image) => (&image.data, &image.mime_type),
        ContentBlock::Resource(resource) => match &resource.resource {
            ResourceContents::BlobResourceContents { mime_type: Some(media_type), blob, .. } => {
                (blob, media_type)
            }
            _ => return None,
        },
        _ => return None,
    };

    SHOWN
        .contains(&media_type.as_str())
        .then(|| ToolImage { data_base64: data.clone(), media_type: media_type.clone() })
}
