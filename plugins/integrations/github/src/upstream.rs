use std::collections::HashSet;
use std::time::Duration;

use reqwest::Client;
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderName, HeaderValue};
use reqwest::redirect::Policy;
use rmcp::ServiceExt;
use rmcp::model::{CallToolRequestParams, CallToolResult, PaginatedRequestParams, Tool};
use rmcp::service::{ClientInitializeError, RoleClient, RunningService, ServiceError};
use rmcp::transport::streamable_http_client::{StreamableHttpClientTransportConfig, StreamableHttpError};
use rmcp::transport::{DynamicTransportError, StreamableHttpClientTransport};
use secrecy::{ExposeSecret, SecretString};
use serde_json::Value;
use tokio::time::timeout;
use tracing::warn;

use crate::account::{GithubAccount, TokenAccess};
use crate::client::GithubApi;
use crate::errors::GithubError;
use crate::schema::JsonObject;
use crate::settings::GithubSettings;
use crate::{NAME, WRITES};

const READ_LIMIT: Duration = Duration::from_secs(30);
const DISCOVERY_LIMIT: Duration = Duration::from_secs(10);
const CALL_LIMIT: Duration = Duration::from_secs(60);
const MAX_PAGES: usize = 20;
const MAX_DESCRIPTION: usize = 4_000;
const MAX_SCHEMA: usize = 64 * 1024;
const UNCHALLENGED: &str = "HTTP 401";

type Connection = RunningService<RoleClient, ()>;

#[derive(Debug, thiserror::Error)]
enum UpstreamError {
    #[error(transparent)]
    Token(#[from] GithubError),
    #[error("the server's address or headers can't be used")]
    Configuration,
    #[error("the handshake failed")]
    Handshake,
    #[error("the server refused the token before the request was sent")]
    HandshakeRefused,
    #[error("the request failed")]
    Request,
    #[error("the server refused the token for the request")]
    RequestRefused,
    #[error("the server lists too many pages of tools")]
    TooManyPages,
    #[error("the server took too long")]
    Timeout,
}

impl UpstreamError {
    fn is_unsent(&self) -> bool {
        matches!(self, Self::Token(_) | Self::Configuration | Self::Handshake | Self::HandshakeRefused)
    }
}

pub struct Upstream<'a> {
    pub api: &'a GithubApi,
    pub settings: &'a GithubSettings,
    pub account: &'a GithubAccount,
}

impl Upstream<'_> {
    pub async fn discover(&self, access: TokenAccess, wanted: &[&str]) -> Vec<Tool> {
        if self.settings.mcp_url.is_none() {
            return Vec::new();
        }

        let listed = self.authorized(access, true, list);
        let listed = timeout(DISCOVERY_LIMIT, listed).await.unwrap_or(Err(UpstreamError::Timeout));

        match listed {
            Ok(tools) => usable(tools, wanted),
            Err(error) => {
                warn!(reason = %error, "GitHub's MCP server didn't list its tools");
                Vec::new()
            }
        }
    }

    pub async fn call(
        &self,
        access: TokenAccess,
        tool: &str,
        arguments: JsonObject,
    ) -> Result<CallToolResult, GithubError> {
        let params = CallToolRequestParams::new(tool.to_owned()).with_arguments(arguments);
        let reads = matches!(access, TokenAccess::Read);
        let called = self.authorized(access, reads, |connection| {
            let params = params.clone();
            async move { connection.call_tool(params).await.map_err(|error| failed_request(&error)) }
        });
        let called = timeout(CALL_LIMIT, called).await.unwrap_or(Err(UpstreamError::Timeout));

        called.map_err(|error| {
            warn!(tool, reason = %error, "GitHub's MCP server didn't answer a call");
            if reads || error.is_unsent() { GithubError::Unreached } else { GithubError::Lost }
        })
    }

    async fn authorized<T, F>(
        &self,
        access: TokenAccess,
        repeatable: bool,
        work: impl Fn(Connection) -> F,
    ) -> Result<T, UpstreamError>
    where
        F: Future<Output = Result<T, UpstreamError>>,
    {
        let request = self.account.token_request(access);
        let mut repeated = false;

        loop {
            let token = self.api.token(self.account, &request).await?;
            let answered = match self.connect(access, &token).await {
                Ok(connection) => work(connection).await,
                Err(error) => Err(error),
            };
            let repeats = match &answered {
                Err(UpstreamError::HandshakeRefused) => true,
                Err(UpstreamError::RequestRefused) => repeatable,
                _ => return answered,
            };

            self.api.forget(self.account, &request, &token).await;

            if repeated || !repeats {
                return answered;
            }

            repeated = true;
        }
    }

    async fn connect(&self, access: TokenAccess, token: &SecretString) -> Result<Connection, UpstreamError> {
        let url = self.settings.mcp_url.as_deref().ok_or(UpstreamError::Configuration)?;
        let config = StreamableHttpClientTransportConfig::with_uri(url).reinit_on_expired_session(false);
        let transport = StreamableHttpClientTransport::with_client(self.client(access, token)?, config);

        ().serve(transport).await.map_err(|error| failed_handshake(&error))
    }

    fn client(&self, access: TokenAccess, token: &SecretString) -> Result<Client, UpstreamError> {
        let named = match access {
            TokenAccess::Read => vec![
                ("x-mcp-readonly", "true".to_owned()),
                ("x-mcp-toolsets", self.settings.mcp_toolsets.clone()),
            ],
            TokenAccess::Write => vec![("x-mcp-tools", WRITES.join(","))],
        };
        let mut headers = HeaderMap::new();

        for (name, value) in named {
            headers.insert(HeaderName::from_static(name), header(&value)?);
        }

        let mut bearer = header(&format!("Bearer {}", token.expose_secret()))?;
        bearer.set_sensitive(true);
        headers.insert(AUTHORIZATION, bearer);

        let client = Client::builder()
            .default_headers(headers)
            .read_timeout(READ_LIMIT)
            .redirect(Policy::none())
            .no_proxy();
        client.build().map_err(|_| UpstreamError::Configuration)
    }
}

fn header(value: &str) -> Result<HeaderValue, UpstreamError> {
    value.parse().map_err(|_| UpstreamError::Configuration)
}

async fn list(connection: Connection) -> Result<Vec<Tool>, UpstreamError> {
    let mut tools = Vec::new();
    let mut cursor = None;

    for _ in 0..MAX_PAGES {
        let params = PaginatedRequestParams::default().with_cursor(cursor);
        let page = connection.list_tools(Some(params)).await.map_err(|error| failed_request(&error))?;

        tools.extend(page.tools);
        cursor = page.next_cursor;

        if cursor.is_none() {
            return Ok(tools);
        }
    }

    Err(UpstreamError::TooManyPages)
}

fn usable(tools: Vec<Tool>, wanted: &[&str]) -> Vec<Tool> {
    let mut known = HashSet::new();
    let mut usable = Vec::new();

    for mut tool in tools {
        if !wanted.contains(&&*tool.name) || !known.insert(tool.name.clone()) {
            continue;
        }

        if Value::Object((*tool.input_schema).clone()).to_string().len() > MAX_SCHEMA {
            warn!(tool = %tool.name, "skipped an MCP tool because its schema is too large");
            continue;
        }

        let name = format!("{NAME}_{}", tool.name);
        let description = tool.description.as_deref().filter(|description| !description.is_empty());
        let description: String = description.unwrap_or(&name).chars().take(MAX_DESCRIPTION).collect();
        tool.description = Some(description.into());
        tool.name = name.into();
        usable.push(tool);
    }

    usable
}

fn failed_handshake(error: &ClientInitializeError) -> UpstreamError {
    match error {
        ClientInitializeError::TransportError { error, .. } if refused_token(error) => {
            UpstreamError::HandshakeRefused
        }
        _ => UpstreamError::Handshake,
    }
}

fn failed_request(error: &ServiceError) -> UpstreamError {
    match error {
        ServiceError::TransportSend(error) if refused_token(error) => UpstreamError::RequestRefused,
        _ => UpstreamError::Request,
    }
}

fn refused_token(error: &DynamicTransportError) -> bool {
    match error.error.downcast_ref::<StreamableHttpError<reqwest::Error>>() {
        Some(StreamableHttpError::AuthRequired(_)) => true,
        Some(StreamableHttpError::UnexpectedServerResponse(answer)) => answer.starts_with(UNCHALLENGED),
        _ => false,
    }
}
