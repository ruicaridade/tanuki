use std::collections::BTreeMap;
use std::time::Duration;

use futures::FutureExt;
use futures::future::BoxFuture;
use reqwest::Client;
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderName, HeaderValue};
use reqwest::redirect::Policy;
use rmcp::ServiceExt;
use rmcp::model::{
    CallToolRequestParams, CallToolResult, ContentBlock, MetaObject, PaginatedRequestParams,
    RequestMetaObject, Tool,
};
use rmcp::service::{ClientInitializeError, RoleClient, RunningService, ServiceError};
use rmcp::transport::streamable_http_client::{StreamableHttpClientTransportConfig, StreamableHttpError};
use rmcp::transport::{DynamicTransportError, StreamableHttpClientTransport};
use secrecy::{ExposeSecret, SecretString};
use serde_json::Value;
use tanuki::Result;
use tanuki::error::Failure;
use tanuki::schema::JsonObject;
use tanuki::schema::access::BotAccessLevel;
use tanuki::schema::mcp::{McpContent, McpDefinition, McpResult, McpToolDeclaration};
use tanuki::schema::permission::{Decision, ToolPermission};
use tanuki::tracing::warn;
use tanuki::turn::{McpServer, ServerToken};
use tokio::time::timeout;

use crate::mcp::McpToolError;

const READ_LIMIT: Duration = Duration::from_secs(30);
const DISCOVERY_LIMIT: Duration = Duration::from_secs(10);
const CALL_LIMIT: Duration = Duration::from_secs(60);
const OWN_CALL_LIMIT: Duration = Duration::from_secs(330);
const MAX_PAGES: usize = 20;
const MAX_DESCRIPTION: usize = 4_000;
const MAX_SCHEMA: usize = 64 * 1024;
const UNCHALLENGED: &str = "HTTP 401";

type Connection = RunningService<RoleClient, ()>;

#[derive(Debug, thiserror::Error, Failure)]
enum UpstreamError {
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

#[derive(Debug, thiserror::Error, Failure)]
#[error("the server didn't list its tools: {reason}")]
#[failure(status = UNPROCESSABLE_ENTITY, name = "McpSurveyError")]
struct SurveyError {
    reason: String,
}

pub async fn discover(server: &McpServer, permissions: &[&ToolPermission]) -> Vec<McpDefinition> {
    if permissions.is_empty() {
        return Vec::new();
    }

    let listed = authorized(server, true, |connection| list(connection, server, permissions).boxed());

    match limited(DISCOVERY_LIMIT, listed).await {
        Ok(definitions) => definitions,
        Err(error) => {
            warn!(server = server.prefix, reason = error.name(), "MCP discovery failed");
            Vec::new()
        }
    }
}

pub async fn survey(server: &McpServer) -> Result<Vec<McpToolDeclaration>> {
    let listed = authorized(server, true, |connection| list_all(connection).boxed());

    let tools = limited(DISCOVERY_LIMIT, listed).await.map_err(|error| {
        warn!(server = server.prefix, reason = error.name(), "MCP discovery failed");
        SurveyError { reason: error.to_string() }
    })?;

    let mut declared: Vec<_> = tools.iter().filter_map(declare).collect();
    declared.sort_by(|one, other| one.name.cmp(&other.name));
    declared.dedup_by(|one, other| one.name == other.name);
    Ok(declared)
}

pub async fn forward(
    server: &McpServer,
    permission: &ToolPermission,
    arguments: JsonObject,
) -> Result<McpResult> {
    let name = &*permission.name;
    let tool = name.strip_prefix(&format!("{}_", server.prefix)).unwrap_or(name).to_owned();
    let params = CallToolRequestParams::new(tool).with_arguments(arguments);
    let repeatable = !permission.external_write;
    let called = authorized(server, repeatable, |connection| call(connection, params.clone()).boxed());

    limited(CALL_LIMIT, called).await.map_err(|error| {
        warn!(tool = name, reason = error.name(), "MCP invocation failed");
        McpToolError::Gateway { reason: "Upstream MCP request failed" }.into()
    })
}

pub enum Called {
    Answered(Box<CallToolResult>),
    Unsent(String),
    Refused(String),
    Lost,
}

pub async fn list_tools(server: &McpServer) -> Result<Vec<Tool>> {
    let listed = authorized(server, true, |connection| list_all(connection).boxed());
    limited(DISCOVERY_LIMIT, listed).await
}

pub async fn call_tool(server: &McpServer, tool: &str, arguments: JsonObject, meta: JsonObject) -> Called {
    let connection = match limited(DISCOVERY_LIMIT, connect(server, None)).await {
        Ok(connection) => connection,
        Err(error) => return Called::Unsent(error.to_string()),
    };
    let mut params = CallToolRequestParams::new(tool.to_owned()).with_arguments(arguments);
    params.meta = Some(RequestMetaObject(MetaObject(meta)));

    match timeout(OWN_CALL_LIMIT, connection.call_tool(params)).await {
        Ok(Ok(result)) => Called::Answered(Box::new(result)),
        Ok(Err(ServiceError::McpError(error))) => Called::Refused(error.message.into_owned()),
        Ok(Err(_)) | Err(_) => Called::Lost,
    }
}

async fn authorized<'a, T>(
    server: &'a McpServer,
    repeatable: bool,
    work: impl Fn(Connection) -> BoxFuture<'a, Result<T>>,
) -> Result<T> {
    let token = match &server.token {
        ServerToken::None => None,
        ServerToken::Fixed(token) => Some(token.clone()),
        ServerToken::Issued(issuer) => Some(issuer.issue().await?),
    };

    let attempt = async |token| work(connect(server, token).await?).await;
    let error = match attempt(token.as_ref()).await {
        Ok(answer) => return Ok(answer),
        Err(error) => error,
    };
    let (ServerToken::Issued(issuer), Some(refused)) = (&server.token, &token) else {
        return Err(error);
    };
    let repeatable = match error.find::<UpstreamError>() {
        Some(UpstreamError::HandshakeRefused) => true,
        Some(UpstreamError::RequestRefused) => repeatable,
        _ => return Err(error),
    };

    issuer.forget(refused).await;

    if !repeatable {
        return Err(error);
    }

    attempt(Some(&issuer.issue().await?)).await
}

async fn list(
    connection: Connection,
    server: &McpServer,
    permissions: &[&ToolPermission],
) -> Result<Vec<McpDefinition>> {
    let mut definitions = Vec::new();

    for tool in list_all(connection).await? {
        let name = format!("{}_{}", server.prefix, tool.name);
        let Some(permission) = permissions.iter().find(|permission| *permission.name == *name) else {
            continue;
        };

        if !readable(server, &tool.name) {
            continue;
        }

        if definitions.iter().any(|known: &McpDefinition| known.name == name) {
            warn!(tool = name, "skipped an MCP tool because its server lists it twice");
            continue;
        }

        let description = [Some(permission.description.as_str()), tool.description.as_deref()]
            .into_iter()
            .flatten()
            .find(|description| !description.is_empty())
            .unwrap_or(&name)
            .chars()
            .take(MAX_DESCRIPTION)
            .collect();
        let input_schema = Value::Object((*tool.input_schema).clone());

        if input_schema.to_string().len() > MAX_SCHEMA {
            warn!(tool = name, "skipped an MCP tool because its schema is too large");
            continue;
        }

        definitions.push(McpDefinition { name, description, input_schema });
    }

    Ok(definitions)
}

async fn list_all(connection: Connection) -> Result<Vec<Tool>> {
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

    Err(UpstreamError::TooManyPages.into())
}

fn declare(tool: &Tool) -> Option<McpToolDeclaration> {
    let described = tool.description.as_deref().map(str::trim).filter(|described| !described.is_empty());
    let read_only = tool.annotations.as_ref().and_then(|annotations| annotations.read_only_hint);

    Some(McpToolDeclaration {
        name: tool.name.parse().ok()?,
        description: described.unwrap_or(&tool.name).chars().take(MAX_DESCRIPTION).collect(),
        level: BotAccessLevel::Use,
        read_only: read_only.unwrap_or_default(),
        default: Decision::default(),
        constraints: Vec::new(),
        enforced: BTreeMap::new(),
        arguments: None,
    })
}

async fn call(connection: Connection, params: CallToolRequestParams) -> Result<McpResult> {
    let answered = connection.call_tool(params).await.map_err(|error| failed_request(&error))?;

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

async fn connect(server: &McpServer, token: Option<&SecretString>) -> Result<Connection> {
    let client = match &server.client {
        Some(client) => client.clone(),
        None => client(server, token)?,
    };

    let config =
        StreamableHttpClientTransportConfig::with_uri(server.url.as_str()).reinit_on_expired_session(false);
    let transport = StreamableHttpClientTransport::with_client(client, config);

    Ok(().serve(transport).await.map_err(|error| failed_handshake(&error))?)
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

fn client(server: &McpServer, token: Option<&SecretString>) -> Result<Client> {
    let mut headers = HeaderMap::new();

    for (name, value) in &server.headers {
        headers.insert(
            name.parse::<HeaderName>().map_err(|_| UpstreamError::Configuration)?,
            value.parse::<HeaderValue>().map_err(|_| UpstreamError::Configuration)?,
        );
    }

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

#[cfg(test)]
mod tests {
    use axum::Json;
    use axum::Router;
    use axum::http::StatusCode;
    use axum::response::{IntoResponse, Response};
    use axum::routing::post;
    use serde_json::json;
    use tokio::net::TcpListener;

    use super::*;

    async fn answer(Json(request): Json<Value>) -> Response {
        let tool = json!({ "name": "search", "inputSchema": { "type": "object" } });
        let result = match request["method"].as_str() {
            Some("initialize") => json!({
                "protocolVersion": request["params"]["protocolVersion"],
                "capabilities": { "tools": {} },
                "serverInfo": { "name": "library", "version": "1" },
            }),
            Some("tools/list") => json!({ "tools": [tool, tool] }),
            _ => return StatusCode::ACCEPTED.into_response(),
        };
        Json(json!({ "jsonrpc": "2.0", "id": request["id"], "result": result })).into_response()
    }

    #[tokio::test]
    async fn a_tool_that_a_server_lists_twice_is_offered_once() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/mcp", listener.local_addr().unwrap());
        let served = axum::serve(listener, Router::new().route("/mcp", post(answer)));
        let _serving = tokio::spawn(served.into_future());
        let permission = ToolPermission::upstream("library", "search", "Search");

        let found = discover(&McpServer::new(url, "library"), &[&permission]).await;

        assert_eq!(found.iter().map(|tool| &*tool.name).collect::<Vec<_>>(), ["library_search"]);
    }
}
