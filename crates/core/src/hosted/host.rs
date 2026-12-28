use std::collections::BTreeMap;
use std::time::Duration;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderName, HeaderValue};
use reqwest::redirect::Policy;
use reqwest::{Client, Response, StatusCode};
use secrecy::{ExposeSecret, SecretString};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tanuki::prelude::*;
use tanuki::protocol::{
    CoreAccess, LARGEST_PLUGIN_MESSAGE, PROGRAM_ENVIRONMENT, PluginFailure, ProgramState,
};
use tanuki::turn::McpServer;
use tokio::time::{Instant, sleep, timeout};
use url::Url;

use crate::hosted::access::{Access, Grant};

pub const QUESTION_LIMIT: Duration = Duration::from_secs(90);
pub const WORK_LIMIT: Duration = Duration::from_secs(330);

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
    #[error("{plugin} doesn't answer {path}")]
    #[failure(permanent, unwritten, name = "PluginAnswerMissingError")]
    NotAnswered { plugin: String, path: String },
    #[error("{plugin} answered with something Tanuki can't read")]
    #[failure(status = BAD_GATEWAY, name = "PluginAnswerError")]
    Unreadable { plugin: String },
    #[error("{plugin} was asked, but its answer never came")]
    #[failure(status = GATEWAY_TIMEOUT, name = "PluginAnswerOverdueError")]
    Overdue { plugin: String },
    #[error("{plugin} may have done this, but its answer was lost")]
    #[failure(permanent, name = "PluginAnswerLostError")]
    Lost { plugin: String },
}

pub enum ProgramProblem {
    Unreachable,
    Refused,
    Missing,
    Unreadable,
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

pub struct Host {
    pub url: Url,
    pub token: SecretString,
    pub access: Arc<Access>,
}

pub struct Program {
    pub plugin: &'static str,
    pub access: Arc<Access>,
    url: String,
    client: Client,
    environment: BTreeMap<String, String>,
}

impl Program {
    pub fn new(plugin: &'static str, host: &Host, environment: BTreeMap<String, String>) -> Result<Self> {
        let Host { url, token, access } = host;
        let given = BASE64_STANDARD.encode(serde_json::to_vec(&environment)?);
        let headers = [
            (AUTHORIZATION, secret(&format!("Bearer {}", token.expose_secret()))?),
            (HeaderName::from_static(PROGRAM_ENVIRONMENT), secret(&given)?),
        ];

        let client = Client::builder()
            .default_headers(HeaderMap::from_iter(headers))
            .redirect(Policy::none())
            .no_proxy()
            .build()?;
        let url = format!("{}/{plugin}", url.as_str().trim_end_matches('/'));
        Ok(Self { plugin, access: access.clone(), url, client, environment })
    }

    pub fn is_set(&self, variable: &str) -> bool {
        self.environment.contains_key(variable)
    }

    pub async fn state(&self) -> Result<ProgramState, ProgramProblem> {
        let sent = self.client.get(&self.url).send().await;
        let response = sent.map_err(|_| ProgramProblem::Unreachable)?;

        match response.status() {
            StatusCode::OK => {
                let body = read(response).await.ok_or(ProgramProblem::Unreadable)?;
                serde_json::from_slice(&body).map_err(|_| ProgramProblem::Unreadable)
            }
            StatusCode::UNAUTHORIZED => Err(ProgramProblem::Refused),
            StatusCode::NOT_FOUND => Err(ProgramProblem::Missing),
            _ => Err(ProgramProblem::Unreadable),
        }
    }

    pub fn tools(&self) -> McpServer {
        let server = McpServer::new(format!("{}/mcp", self.url), self.plugin);
        McpServer { client: Some(self.client.clone()), ..server }
    }

    pub fn core(&self, limit: Duration, grant: Grant) -> Result<CoreAccess> {
        self.access.issue(self.plugin, limit, grant)
    }

    pub async fn require<T: DeserializeOwned>(
        &self,
        path: &str,
        question: &impl Serialize,
        limit: Duration,
    ) -> Result<T> {
        let missing = || HostError::NotAnswered { plugin: self.plugin.to_owned(), path: format!("/{path}") };
        Ok(self.ask(path, question, limit).await?.ok_or_else(missing)?)
    }

    pub async fn ask<T: DeserializeOwned>(
        &self,
        path: &str,
        question: &impl Serialize,
        limit: Duration,
    ) -> Result<Option<T>> {
        let response = self.send(path, question, Some(limit)).await?;
        let Some(response) = self.check(response).await? else {
            return Ok(None);
        };

        let body = self.read(response).await?;
        Ok(Some(serde_json::from_slice(&body).map_err(|_| self.unreadable())?))
    }

    pub async fn open(&self, path: &str, question: &impl Serialize, limit: Duration) -> Result<Response> {
        let opening = async { self.check(self.send(path, question, None).await?).await };
        let overdue = |_| HostError::Overdue { plugin: self.plugin.to_owned() };
        let missing = || HostError::NotAnswered { plugin: self.plugin.to_owned(), path: format!("/{path}") };
        Ok(timeout(limit, opening).await.map_err(overdue)??.ok_or_else(missing)?)
    }

    pub fn unreadable(&self) -> HostError {
        HostError::Unreadable { plugin: self.plugin.to_owned() }
    }

    async fn check(&self, response: Response) -> Result<Option<Response>> {
        let status = response.status();

        if status.is_success() {
            return Ok(Some(response));
        }

        let body = self.read(response).await?;

        if status == StatusCode::NOT_FOUND {
            return Ok(None);
        }

        if status == StatusCode::GATEWAY_TIMEOUT {
            return Err(HostError::Overdue { plugin: self.plugin.to_owned() }.into());
        }

        let failure: PluginFailure = serde_json::from_slice(&body).map_err(|_| self.unreadable())?;

        if status == StatusCode::BAD_GATEWAY {
            let (plugin, reason) = (self.plugin.to_owned(), failure.message);
            return Err(HostError::Unavailable { plugin, reason }.into());
        }

        Err(PluginRefusal(failure).into())
    }

    async fn read(&self, response: Response) -> Result<Vec<u8>> {
        let overdue = || HostError::Overdue { plugin: self.plugin.to_owned() };
        Ok(read(response).await.ok_or_else(overdue)?)
    }

    async fn send(&self, path: &str, question: &impl Serialize, limit: Option<Duration>) -> Result<Response> {
        let url = format!("{}/{path}", self.url);
        let deadline = Instant::now() + HOST_START_LIMIT;

        loop {
            let request = self.client.post(&url).json(question);
            let request = match limit {
                Some(limit) => request.timeout(limit),
                None => request,
            };

            match request.send().await {
                Ok(response) => return Ok(response),
                Err(error) if error.is_connect() && Instant::now() < deadline => sleep(PAUSE).await,
                Err(error) if error.is_connect() || error.is_builder() => {
                    let reason = error.without_url().to_string();
                    return Err(HostError::Unavailable { plugin: self.plugin.to_owned(), reason }.into());
                }
                Err(_) => return Err(HostError::Overdue { plugin: self.plugin.to_owned() }.into()),
            }
        }
    }
}

fn secret(value: &str) -> Result<HeaderValue> {
    let mut value: HeaderValue = value.parse().map_err(|_| HostError::Configuration)?;
    value.set_sensitive(true);
    Ok(value)
}

async fn read(mut response: Response) -> Option<Vec<u8>> {
    let mut content = Vec::new();

    while let Some(part) = response.chunk().await.ok()? {
        if content.len() + part.len() > LARGEST_PLUGIN_MESSAGE {
            return None;
        }

        content.extend_from_slice(&part);
    }

    Some(content)
}
