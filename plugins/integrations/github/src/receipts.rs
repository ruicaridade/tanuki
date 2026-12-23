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

    fn link(self, web_url: &str) -> Result<Url> {
        let link = self.html_url.or(self.url).and_then(|link| Url::parse(&link).ok());
        let web = Url::parse(web_url)?;
        Ok(link.filter(|link| link.origin() == web.origin()).ok_or(GithubError::Unreceipted)?)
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
        Ok(self.comment(request, created.id()?, created.link(&self.web_url)?.into()))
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
        let url = Mutation::read(result)?.link(&self.web_url)?;
        let number = url.path().trim_end_matches('/').rsplit('/').next();
        let number = number.and_then(|number| number.parse().ok()).ok_or(GithubError::Unreceipted)?;

        Ok(PullRequestOpened {
            bot_id: self.bot_id,
            connection_id: self.connection_id,
            repository: format!("{}/{}", request.owner, request.repo),
            number,
            head: request.head.into_inner(),
            base: request.base.into_inner(),
            draft: request.draft,
            url: url.into(),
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

#[cfg(test)]
mod tests {
    use serde_json::json;
    use tanuki::prelude::*;
    use tanuki::schema::mcp::McpResult;

    use super::Receipts;

    fn opened(url: &str) -> Option<(u64, String)> {
        let receipts = Receipts {
            bot_id: Uuid::now_v7(),
            connection_id: Uuid::now_v7(),
            web_url: "https://github.example.org".to_owned(),
        };
        let request = json!({
            "owner": "acme", "repo": "app", "head": "scout/fix", "base": "main", "title": "Fix",
        });
        let result = McpResult { structured_content: json!({ "url": url }), ..McpResult::default() };

        receipts
            .opened(serde_json::from_value(request).unwrap(), &result)
            .ok()
            .map(|event| (event.number, event.url))
    }

    #[test]
    fn a_pull_request_link_comes_only_from_the_configured_address() {
        let link = "https://github.example.org/acme/app/pull/7";
        assert_eq!(opened(link), Some((7, link.to_owned())));

        for elsewhere in [
            "https://example.org/acme/app/pull/7",
            "http://github.example.org/acme/app/pull/7",
            "https://github.example.org:8443/acme/app/pull/7",
            "https://github.example.org@example.org/acme/app/pull/7",
        ] {
            assert_eq!(opened(elsewhere), None, "{elsewhere}");
        }
    }
}
