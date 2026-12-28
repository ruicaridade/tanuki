use std::time::Duration;

use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue};
use reqwest::redirect::Policy;
use reqwest::{Client, StatusCode};
use secrecy::{ExposeSecret, SecretString};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tanuki::prelude::*;
use tanuki::protocol::PluginFailure;
use tanuki::turn::McpServer;
use tokio::time::{Instant, sleep};
use url::Url;

const CALL_LIMIT: Duration = Duration::from_secs(90);
const HOST_START_LIMIT: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_millis(250);

#[derive(Debug, thiserror::Error, Failure)]
pub enum HostError {
    #[error(
        "{plugin} runs outside Tanuki; set TANUKI_PLUGIN_HOST_URL and TANUKI_PLUGIN_HOST_TOKEN to use it"
    )]
    #[failure(permanent, name = "PluginHostMissingError")]
    Missing { plugin: String },
    #[error("the plugin host's address or token can't be used")]
    #[failure(permanent, name = "PluginHostConfigurationError")]
    Configuration,
    #[error("{plugin} isn't available: {reason}")]
    #[failure(status = SERVICE_UNAVAILABLE, unwritten, name = "PluginUnavailableError")]
    Unavailable { plugin: String, reason: String },
    #[error("{plugin} answered with something Tanuki can't read")]
    #[failure(status = BAD_GATEWAY, name = "PluginAnswerError")]
    Unreadable { plugin: String },
    #[error("{plugin} may have done this, but its answer was lost")]
    #[failure(permanent, name = "PluginAnswerLostError")]
    Lost { plugin: String },
}

#[derive(Debug, thiserror::Error)]
#[error("{}", .0.message)]
pub struct PluginRefusal(pub PluginFailure);

impl Failure for PluginRefusal {
    fn name(&self) -> &'static str {
        "PluginRefusalError"
    }

    fn permanent(&self) -> bool {
        self.0.permanent
    }

    fn unwritten(&self) -> bool {
        self.0.unwritten
    }
}

pub struct PluginHost {
    url: String,
    client: Client,
}

impl PluginHost {
    pub fn new(url: &Url, token: &SecretString) -> Result<Self> {
        let mut bearer: HeaderValue =
            format!("Bearer {}", token.expose_secret()).parse().map_err(|_| HostError::Configuration)?;
        bearer.set_sensitive(true);

        let client = Client::builder()
            .default_headers(HeaderMap::from_iter([(AUTHORIZATION, bearer)]))
            .timeout(CALL_LIMIT)
            .redirect(Policy::none())
            .no_proxy()
            .build()?;
        Ok(Self { url: url.as_str().trim_end_matches('/').to_owned(), client })
    }

    pub fn tools(&self, plugin: &str) -> McpServer {
        let server = McpServer::new(format!("{}/{plugin}/mcp", self.url), plugin);
        McpServer { client: Some(self.client.clone()), ..server }
    }

    pub async fn ask<T: DeserializeOwned>(
        &self,
        plugin: &str,
        path: &str,
        question: &impl Serialize,
    ) -> Result<Option<T>> {
        let url = format!("{}/{plugin}/{path}", self.url);
        let deadline = Instant::now() + HOST_START_LIMIT;

        let response = loop {
            match self.client.post(&url).json(question).send().await {
                Ok(response) => break response,
                Err(error) if error.is_connect() && Instant::now() < deadline => sleep(PAUSE).await,
                Err(error) => {
                    let reason = error.without_url().to_string();
                    return Err(HostError::Unavailable { plugin: plugin.to_owned(), reason }.into());
                }
            }
        };

        let unreadable = || HostError::Unreadable { plugin: plugin.to_owned() };
        let status = response.status();
        let body = response.bytes().await.map_err(|_| unreadable())?;

        if status == StatusCode::NOT_FOUND {
            return Ok(None);
        }

        if status.is_success() {
            return Ok(Some(serde_json::from_slice(&body).map_err(|_| unreadable())?));
        }

        match serde_json::from_slice::<PluginFailure>(&body) {
            Ok(failure) if status == StatusCode::BAD_GATEWAY => {
                Err(HostError::Unavailable { plugin: plugin.to_owned(), reason: failure.message }.into())
            }
            Ok(failure) => Err(PluginRefusal(failure).into()),
            Err(_) => Err(unreadable().into()),
        }
    }
}
