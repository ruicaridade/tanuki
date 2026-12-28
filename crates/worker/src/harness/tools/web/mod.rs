mod resolver;

use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use futures::StreamExt;
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use reqwest::redirect::Policy;
use reqwest::{Client, Response};
use schemars::JsonSchema;
use serde::Deserialize;
use tanuki_protocol::is_public_page;
use tanuki_provider::{ToolCall, ToolContent, ToolDefinition};
use url::Url;

use super::tool::{Tool, ToolError, arguments, define};
use resolver::PublicResolver;

const TIME_LIMIT: Duration = Duration::from_secs(30);
const LARGEST_PAGE: usize = 50 * 1024 * 1024;
const LONGEST_TEXT: usize = 50_000;
const MOST_REDIRECTS: usize = 10;
const PREFERRED: &str = "text/markdown, text/html;q=0.9, text/plain;q=0.8, */*;q=0.5";

pub struct WebFetch {
    client: Client,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Page {
    url: String,
}

impl WebFetch {
    pub fn new() -> Result<Self, reqwest::Error> {
        let redirects = Policy::custom(|attempt| {
            if attempt.previous().len() > MOST_REDIRECTS {
                attempt.error("too many redirects")
            } else if is_public_page(attempt.url()) {
                attempt.follow()
            } else {
                attempt.error("the page redirects to an address that isn't public")
            }
        });
        let client = Client::builder()
            .no_proxy()
            .timeout(TIME_LIMIT)
            .redirect(redirects)
            .dns_resolver(Arc::new(PublicResolver))
            .build()?;

        Ok(Self { client })
    }
}

#[async_trait]
impl Tool for WebFetch {
    fn definition(&self) -> ToolDefinition {
        define::<Page>("web_fetch", "Read a public web page as Markdown.")
    }

    async fn call(&self, call: &ToolCall) -> Result<Vec<ToolContent>, ToolError> {
        let page: Page = arguments(call)?;
        let url = Url::parse(&page.url)
            .ok()
            .filter(is_public_page)
            .ok_or_else(|| ToolError::told("The URL must be a public HTTP or HTTPS address"))?;

        let response = self
            .client
            .get(url)
            .header(ACCEPT, PREFERRED)
            .send()
            .await
            .and_then(Response::error_for_status)
            .map_err(ToolError::hidden)?;
        let is_html = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|kind| kind.to_str().ok())
            .is_none_or(|kind| kind.contains("html"));
        let body = String::from_utf8_lossy(&body(response).await?).into_owned();

        let text = if is_html { markdown(body).await? } else { body };
        Ok(vec![ToolContent::text(shortened(text))])
    }
}

async fn body(response: Response) -> Result<Vec<u8>, ToolError> {
    let mut content = Vec::new();
    let mut chunks = response.bytes_stream();

    while let Some(chunk) = chunks.next().await {
        content.extend_from_slice(&chunk.map_err(ToolError::hidden)?);
        if content.len() > LARGEST_PAGE {
            return Err(ToolError::told("The page is too large"));
        }
    }

    Ok(content)
}

async fn markdown(html: String) -> Result<String, ToolError> {
    tokio::task::spawn_blocking(move || {
        htmd::HtmlToMarkdown::builder().skip_tags(vec!["script", "style", "noscript"]).build().convert(&html)
    })
    .await
    .map_err(ToolError::hidden)?
    .map_err(ToolError::hidden)
}

fn shortened(text: String) -> String {
    match text.char_indices().nth(LONGEST_TEXT) {
        Some((end, _)) => format!("{}\n\n[The rest of the page is left out]", &text[..end]),
        None => text,
    }
}
