use rmcp::model::{CallToolResult, ContentBlock};
use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;

use crate::errors::GithubError;
use crate::schema::{PullRequestOpen, PullRequestReview};

#[derive(Deserialize)]
struct Mutation {
    html_url: Option<String>,
    url: Option<String>,
}

impl Mutation {
    fn read(result: &CallToolResult) -> Option<Self> {
        if let Some(structured) = result.structured_content.as_ref().filter(|content| !content.is_null()) {
            return Self::deserialize(structured).ok();
        }

        let text = result.content.iter().find_map(ContentBlock::as_text)?;
        serde_json::from_str(&text.text).ok()
    }

    fn link(self, web_url: &str) -> Option<Url> {
        let link = Url::parse(&self.html_url.or(self.url)?).ok()?;
        (link.origin() == Url::parse(web_url).ok()?.origin()).then_some(link)
    }
}

pub fn opened(
    request: &PullRequestOpen,
    result: &CallToolResult,
    web_url: &str,
) -> Result<Value, GithubError> {
    let url = Mutation::read(result).and_then(|created| created.link(web_url));
    let url = url.ok_or(GithubError::Unreceipted)?;
    let number = url.path().trim_end_matches('/').rsplit('/').next();
    let number: u64 = number.and_then(|number| number.parse().ok()).ok_or(GithubError::Unreceipted)?;

    Ok(json!({
        "repository": format!("{}/{}", request.owner, request.repo),
        "number": number,
        "head": request.head,
        "base": request.base,
        "draft": request.draft,
        "url": url,
    }))
}

pub fn reviewed(request: &PullRequestReview, web_url: &str) -> Value {
    let repository = format!("{}/{}", request.owner, request.repo);
    let url = format!("{web_url}/{repository}/pull/{}", request.number);

    json!({
        "repository": repository,
        "number": request.number,
        "review_id": null,
        "state": request.event.state(),
        "url": url,
    })
}

#[cfg(test)]
mod tests {
    use rmcp::model::CallToolResult;
    use serde_json::{Value, from_value, json};

    use super::opened;

    fn receipt(url: &str) -> Option<Value> {
        let request = json!({
            "owner": "acme", "repo": "app", "head": "scout/fix", "base": "main", "title": "Fix",
        });
        let result = CallToolResult::structured(json!({ "url": url }));
        opened(&from_value(request).unwrap(), &result, "https://github.example.org").ok()
    }

    #[test]
    fn a_pull_request_link_comes_only_from_the_configured_address() {
        let link = "https://github.example.org/acme/app/pull/7";
        let event = receipt(link).unwrap();
        assert_eq!((&event["number"], &event["url"]), (&json!(7), &json!(link)));

        for elsewhere in [
            "https://example.org/acme/app/pull/7",
            "http://github.example.org/acme/app/pull/7",
            "https://github.example.org:8443/acme/app/pull/7",
            "https://github.example.org@example.org/acme/app/pull/7",
        ] {
            assert_eq!(receipt(elsewhere), None, "{elsewhere}");
        }
    }
}
