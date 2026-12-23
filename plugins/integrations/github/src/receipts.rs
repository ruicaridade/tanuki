use serde::Deserialize;
use serde_json::Value;
use tanuki::prelude::*;
use tanuki::schema::mcp::{McpContent, McpResult};
use tanuki::schema::{JsonObject, parse};
use tanuki::turn::ReceiptOf;
use url::Url;

use crate::errors::GithubError;
use crate::events::{CommentCreated, PullRequestOpened, ReviewSubmitted};
use crate::schema::{CommentInput, PullRequestOpen, PullRequestReview};

#[derive(Deserialize)]
struct Mutation {
    id: Option<Value>,
    html_url: Option<String>,
    url: Option<String>,
}

impl Mutation {
    fn read(result: &McpResult) -> Result<Self> {
        if !result.structured_content.is_null() {
            return Ok(Self::deserialize(&result.structured_content)?);
        }

        let text = result.content.iter().find_map(|content| match content {
            McpContent::Text { text } => Some(text),
            _ => None,
        });
        Ok(serde_json::from_str(text.ok_or(GithubError::Unreceipted)?)?)
    }

    fn id(&self) -> Result<u64> {
        let id = match &self.id {
            Some(Value::String(text)) => text.parse().ok(),
            Some(number) => number.as_u64(),
            None => None,
        };
        Ok(id.ok_or(GithubError::Unreceipted)?)
    }

    fn link(self) -> Result<String> {
        Ok(self.html_url.or(self.url).ok_or(GithubError::Unreceipted)?)
    }
}

#[derive(Clone)]
pub struct Receipts {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub web_url: String,
}

impl Receipts {
    pub fn with<E: Emit + 'static>(
        &self,
        read: fn(&Self, JsonObject, &McpResult) -> Result<E>,
    ) -> Option<ReceiptOf> {
        let receipts = self.clone();
        Some(Arc::new(move |arguments, result| {
            Ok(read(&receipts, arguments.clone(), result)?.into_occurrence())
        }))
    }

    pub fn commented(&self, arguments: JsonObject, result: &McpResult) -> Result<CommentCreated> {
        let request: CommentInput = parse(arguments.into())?;
        let created = Mutation::read(result)?;
        Ok(self.comment(request, created.id()?, created.link()?))
    }

    pub fn comment(&self, request: CommentInput, comment_id: u64, url: String) -> CommentCreated {
        CommentCreated {
            bot_id: self.bot_id,
            connection_id: self.connection_id,
            repository: format!("{}/{}", request.owner, request.repo),
            number: request.issue_number,
            comment_id,
            url,
        }
    }

    pub fn opened(&self, arguments: JsonObject, result: &McpResult) -> Result<PullRequestOpened> {
        let request: PullRequestOpen = parse(arguments.into())?;
        let url = Mutation::read(result)?.link()?;
        let address = Url::parse(&url)?;
        let number = address.path().trim_end_matches('/').rsplit('/').next();
        let number = number.and_then(|number| number.parse().ok()).ok_or(GithubError::Unreceipted)?;

        Ok(PullRequestOpened {
            bot_id: self.bot_id,
            connection_id: self.connection_id,
            repository: format!("{}/{}", request.owner, request.repo),
            number,
            head: request.head.into_inner(),
            base: request.base.into_inner(),
            draft: request.draft,
            url,
        })
    }

    pub fn reviewed(&self, arguments: JsonObject, _result: &McpResult) -> Result<ReviewSubmitted> {
        let request: PullRequestReview = parse(arguments.into())?;
        let repository = format!("{}/{}", request.owner, request.repo);
        let url = format!("{}/{repository}/pull/{}", self.web_url, request.number);

        Ok(ReviewSubmitted {
            bot_id: self.bot_id,
            connection_id: self.connection_id,
            repository,
            number: request.number,
            review_id: None,
            state: request.event.state().to_owned(),
            url,
        })
    }
}
