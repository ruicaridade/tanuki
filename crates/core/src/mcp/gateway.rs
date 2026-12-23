use std::time::Duration;

use reqwest::Client;
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderName, HeaderValue};
use reqwest::redirect::Policy;
use rmcp::ServiceExt;
use rmcp::model::{CallToolRequestParams, ContentBlock, PaginatedRequestParams};
use rmcp::service::{RoleClient, RunningService};
use rmcp::transport::StreamableHttpClientTransport;
use rmcp::transport::streamable_http_client::StreamableHttpClientTransportConfig;
use secrecy::ExposeSecret;
use serde_json::Value;
use tanuki::Result;
use tanuki::error::Failure;
use tanuki::schema::JsonObject;
use tanuki::schema::mcp::{McpContent, McpDefinition, McpResult};
use tanuki::schema::permission::ToolPermission;
use tanuki::tracing::warn;
use tanuki::turn::{McpServer, ServerToken};
use tokio::time::timeout;

use crate::mcp::McpToolError;

const READ_LIMIT: Duration = Duration::from_secs(30);
const DISCOVERY_LIMIT: Duration = Duration::from_secs(10);
const CALL_LIMIT: Duration = Duration::from_secs(60);
const MAX_PAGES: usize = 20;

#[derive(Debug, thiserror::Error, Failure)]
enum UpstreamError {
    #[error("the server's address or headers can't be used")]
    Configuration,
    #[error("the handshake failed")]
    Handshake,
    #[error("the request failed")]
    Request,
    #[error("the server lists too many pages of tools")]
    TooManyPages,
    #[error("the server took too long")]
    Timeout,
}

pub async fn discover(server: &McpServer, permissions: &[&ToolPermission]) -> Vec<McpDefinition> {
    if permissions.is_empty() {
        return Vec::new();
    }

    match limited(DISCOVERY_LIMIT, list(server, permissions)).await {
        Ok(definitions) => definitions,
        Err(error) => {
            warn!(server = server.prefix, reason = error.name(), "MCP discovery failed");
            Vec::new()
        }
    }
}

pub async fn forward(server: &McpServer, name: &str, arguments: JsonObject) -> Result<McpResult> {
    limited(CALL_LIMIT, call(server, name, arguments)).await.map_err(|error| {
        warn!(tool = name, reason = error.name(), "MCP invocation failed");
        McpToolError::Gateway { reason: "Upstream MCP request failed" }.into()
    })
}

async fn list(server: &McpServer, permissions: &[&ToolPermission]) -> Result<Vec<McpDefinition>> {
    let connection = connect(server).await?;
    let mut definitions = Vec::new();
    let mut cursor = None;

    for _ in 0..MAX_PAGES {
        let params = PaginatedRequestParams::default().with_cursor(cursor);
        let page = connection.list_tools(Some(params)).await.map_err(|_| UpstreamError::Request)?;

        for tool in page.tools {
            let name = format!("{}_{}", server.prefix, tool.name);
            let Some(permission) = permissions.iter().find(|permission| *permission.name == *name) else {
                continue;
            };

            if !readable(server, &tool.name) {
                continue;
            }

            let description = [Some(permission.description.as_str()), tool.description.as_deref()]
                .into_iter()
                .flatten()
                .find(|description| !description.is_empty())
                .unwrap_or(&name)
                .to_owned();
            let input_schema = Value::Object((*tool.input_schema).clone());
            definitions.push(McpDefinition { name, description, input_schema });
        }

        cursor = page.next_cursor;

        if cursor.is_none() {
            return Ok(definitions);
        }
    }

    Err(UpstreamError::TooManyPages.into())
}

async fn call(server: &McpServer, name: &str, arguments: JsonObject) -> Result<McpResult> {
    let connection = connect(server).await?;
    let tool = name.strip_prefix(&format!("{}_", server.prefix)).unwrap_or(name).to_owned();
    let params = CallToolRequestParams::new(tool).with_arguments(arguments);
    let answered = connection.call_tool(params).await.map_err(|_| UpstreamError::Request)?;

    let content = answered.content.iter().map(content).collect::<Result<_>>()?;
    let structured_content = answered.structured_content.unwrap_or_default();
    Ok(McpResult { content, structured_content, is_error: answered.is_error.unwrap_or_default() })
}

fn content(block: &ContentBlock) -> Result<McpContent> {
    Ok(serde_json::from_value(serde_json::to_value(block)?)?)
}

fn readable(server: &McpServer, tool: &str) -> bool {
    server.read_prefixes.is_empty() || server.read_prefixes.iter().any(|prefix| tool.starts_with(prefix))
}

async fn connect(server: &McpServer) -> Result<RunningService<RoleClient, ()>> {
    let client = match &server.client {
        Some(client) => client.clone(),
        None => client(server).await?,
    };

    let config = StreamableHttpClientTransportConfig::with_uri(server.url.as_str());
    let transport = StreamableHttpClientTransport::with_client(client, config);
    Ok(().serve(transport).await.map_err(|_| UpstreamError::Handshake)?)
}

async fn client(server: &McpServer) -> Result<Client> {
    let mut headers = HeaderMap::new();

    for (name, value) in &server.headers {
        headers.insert(
            name.parse::<HeaderName>().map_err(|_| UpstreamError::Configuration)?,
            value.parse::<HeaderValue>().map_err(|_| UpstreamError::Configuration)?,
        );
    }

    let token = match &server.token {
        ServerToken::None => None,
        ServerToken::Fixed(token) => Some(token.clone()),
        ServerToken::Issued(issue) => Some(issue().await?),
    };

    if let Some(token) = token {
        let bearer = format!("Bearer {}", token.expose_secret());
        let mut bearer = bearer.parse::<HeaderValue>().map_err(|_| UpstreamError::Configuration)?;
        bearer.set_sensitive(true);
        headers.insert(AUTHORIZATION, bearer);
    }

    let client = Client::builder()
        .default_headers(headers)
        .read_timeout(READ_LIMIT)
        .redirect(Policy::none())
        .no_proxy();
    Ok(client.build()?)
}

async fn limited<T>(limit: Duration, work: impl Future<Output = Result<T>>) -> Result<T> {
    timeout(limit, work).await.unwrap_or_else(|_| Err(UpstreamError::Timeout.into()))
}
