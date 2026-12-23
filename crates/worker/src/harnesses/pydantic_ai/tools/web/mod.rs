mod addresses;

use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt;
use reqwest::header::{ACCEPT, CONTENT_TYPE};
use reqwest::redirect::Policy;
use reqwest::{Client, Response};
use rig_core::tool::{Tool, ToolContext, ToolExecutionError, args_schema};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;
use url::Url;

use addresses::{PublicResolver, is_allowed};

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
    pub fn new() -> Result<Self, ToolExecutionError> {
        let redirects = Policy::custom(|attempt| {
            if attempt.previous().len() > MOST_REDIRECTS {
                attempt.error("too many redirects")
            } else if is_allowed(attempt.url()) {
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
            .build()
            .map_err(ToolExecutionError::from_error)?;

        Ok(Self { client })
    }
}

impl Tool for WebFetch {
    const NAME: &'static str = "web_fetch";
    type Args = Page;
    type Output = String;
    type Error = ToolExecutionError;

    fn description(&self) -> String {
        "Read a public web page as Markdown.".to_owned()
    }

    fn parameters(&self) -> Value {
        args_schema::<Page>()
    }

    async fn call(&self, _: &mut ToolContext, page: Page) -> Result<String, ToolExecutionError> {
        let url = Url::parse(&page.url).ok().filter(is_allowed).ok_or_else(|| {
            ToolExecutionError::invalid_args("The URL must be a public HTTP or HTTPS address")
        })?;

        let response = self
            .client
            .get(url)
            .header(ACCEPT, PREFERRED)
            .send()
            .await
            .and_then(Response::error_for_status)
            .map_err(ToolExecutionError::from_error)?;
        let is_html = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|kind| kind.to_str().ok())
            .is_none_or(|kind| kind.contains("html"));
        let body = String::from_utf8_lossy(&body(response).await?).into_owned();

        let text = if is_html { markdown(body).await? } else { body };
        Ok(shortened(text))
    }
}

async fn body(response: Response) -> Result<Vec<u8>, ToolExecutionError> {
    let mut content = Vec::new();
    let mut chunks = response.bytes_stream();

    while let Some(chunk) = chunks.next().await {
        content.extend_from_slice(&chunk.map_err(ToolExecutionError::from_error)?);
        if content.len() > LARGEST_PAGE {
            return Err(ToolExecutionError::other("The page is too large"));
        }
    }

    Ok(content)
}

async fn markdown(html: String) -> Result<String, ToolExecutionError> {
    tokio::task::spawn_blocking(move || {
        htmd::HtmlToMarkdown::builder()
            .skip_tags(vec!["script", "style", "noscript"])
            .build()
            .convert(&html)
    })
    .await
    .map_err(ToolExecutionError::from_error)?
    .map_err(ToolExecutionError::from_error)
}

fn shortened(text: String) -> String {
    match text.char_indices().nth(LONGEST_TEXT) {
        Some((end, _)) => format!("{}\n\n[The rest of the page is left out]", &text[..end]),
        None => text,
    }
}
