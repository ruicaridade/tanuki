use std::error::Error;
use std::time::Duration;

use reqwest::Client;
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderValue};
use reqwest::redirect::Policy;
use rmcp::model::{CallToolRequestParams, JsonObject};
use rmcp::service::{ClientInitializeError, RunningService};
use rmcp::transport::streamable_http_client::{StreamableHttpClientTransportConfig, StreamableHttpError};
use rmcp::transport::{DynamicTransportError, StreamableHttpClientTransport};
use rmcp::{RoleClient, ServiceError, ServiceExt};
use secrecy::ExposeSecret;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;
use tokio::sync::Mutex;
use tracing::warn;
use uuid::Uuid;

use crate::errors::{AdapterError, Result};
use crate::settings::Settings;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);
const UNAUTHORIZED: &str = "HTTP 401";

type Connection = RunningService<RoleClient, ()>;

pub struct TanukiClient {
    http: Client,
    endpoint: String,
    connection: Mutex<Option<Connection>>,
}

#[derive(Clone, Deserialize)]
pub struct ReachableBot {
    pub name: String,
    pub display_name: String,
    pub description: String,
}

#[derive(Deserialize)]
struct ReachableBots {
    bots: Vec<ReachableBot>,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReplyStatus {
    Pending,
    Completed,
    Skipped,
    Failed,
}

#[derive(Deserialize)]
pub struct Reply {
    pub message_id: Uuid,
    pub status: ReplyStatus,
    pub text: Option<String>,
    pub reason: Option<String>,
    pub awaiting_approval: bool,
    pub approval_page: Option<String>,
    pub approvals: Vec<PendingApproval>,
    #[serde(default)]
    pub progress: Option<Vec<Entry>>,
    #[serde(default, alias = "experts")]
    pub team_tasks: Vec<TeamTask>,
}

#[derive(Deserialize)]
pub struct TeamTask {
    pub task_id: Uuid,
    pub bot: String,
    pub bot_display_name: String,
    pub description: String,
    pub text: String,
    pub status: TaskStatus,
    pub awaiting_approval: bool,
    pub result: Option<String>,
    pub progress: Vec<Entry>,
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Queued,
    #[serde(alias = "waiting")]
    Running,
    Completed,
    Failed,
    Skipped,
    Stopped,
}

#[derive(Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Entry {
    Text { id: u32, text: String },
    Tool { id: u32, tool: String, detail: Option<String>, status: ToolStatus },
}

#[derive(Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ToolStatus {
    Running,
    Done,
    Failed,
}

#[derive(Clone, Deserialize)]
pub struct PendingApproval {
    pub approval_id: Uuid,
    #[serde(default)]
    pub bot: Option<String>,
    #[serde(default)]
    pub bot_display_name: Option<String>,
    pub tool: String,
    pub arguments: String,
}

impl TanukiClient {
    pub fn new(settings: &Settings) -> Result<Self> {
        let bearer = format!("Bearer {}", settings.token.expose_secret());
        let mut authorization = HeaderValue::from_str(&bearer).map_err(|_| AdapterError::Token)?;
        authorization.set_sensitive(true);

        let http = Client::builder()
            .default_headers(HeaderMap::from_iter([(AUTHORIZATION, authorization)]))
            .redirect(Policy::none())
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT)
            .build()
            .map_err(|error| unreachable(&error))?;

        Ok(Self { http, endpoint: settings.endpoint(), connection: Mutex::default() })
    }

    pub async fn list_bots(&self) -> Result<Vec<ReachableBot>> {
        let reachable: ReachableBots = self.call("list_bots", JsonObject::new()).await?;
        Ok(reachable.bots)
    }

    pub async fn message_bot(&self, bot: &str, text: &str, conversation_id: &str) -> Result<Reply> {
        let arguments = JsonObject::from_iter([
            ("bot".to_owned(), json!(bot)),
            ("text".to_owned(), json!(text)),
            ("conversation_id".to_owned(), json!(conversation_id)),
        ]);
        self.connect().await?;

        self.call("message_bot", arguments).await.map_err(|error| match error {
            AdapterError::Unreachable => AdapterError::MessageUncertain,
            error => error,
        })
    }

    pub async fn read_reply(&self, bot: &str, message_id: Uuid) -> Result<Reply> {
        let arguments = JsonObject::from_iter([
            ("bot".to_owned(), json!(bot)),
            ("message_id".to_owned(), json!(message_id)),
            ("wait".to_owned(), json!(false)),
        ]);
        self.call("read_reply", arguments).await
    }

    pub async fn stop(&self, bot: &str, message_id: Uuid) -> Result<Reply> {
        let arguments = JsonObject::from_iter([
            ("bot".to_owned(), json!(bot)),
            ("message_id".to_owned(), json!(message_id)),
        ]);
        self.call("stop_bot", arguments).await
    }

    pub async fn decide(
        &self,
        bot: &str,
        message_id: Uuid,
        approval_id: Uuid,
        approved: bool,
    ) -> Result<Reply> {
        let arguments = JsonObject::from_iter([
            ("bot".to_owned(), json!(bot)),
            ("message_id".to_owned(), json!(message_id)),
            ("approval_id".to_owned(), json!(approval_id)),
            ("approved".to_owned(), json!(approved)),
        ]);
        self.call("decide_approval", arguments).await
    }

    async fn call<T: DeserializeOwned>(&self, tool: &'static str, arguments: JsonObject) -> Result<T> {
        let peer = self.connect().await?;
        let request = CallToolRequestParams::new(tool).with_arguments(arguments);

        let answer = match peer.call_tool(request).await {
            Ok(answer) => answer,
            Err(ServiceError::McpError(error)) => {
                return Err(AdapterError::Refused(error.message.into_owned()));
            }
            Err(error) => {
                self.connection.lock().await.take();
                return Err(failed_request(&error));
            }
        };

        if answer.is_error == Some(true) {
            let reason =
                answer.content.iter().find_map(|block| block.as_text()).map(|text| text.text.clone());
            return Err(AdapterError::Refused(reason.unwrap_or_else(|| format!("Tanuki refused {tool}"))));
        }

        Ok(answer.into_typed()?)
    }

    async fn connect(&self) -> Result<rmcp::Peer<RoleClient>> {
        let mut connection = self.connection.lock().await;

        if let Some(open) = connection.as_ref().filter(|open| !open.is_closed()) {
            return Ok(open.peer().clone());
        }

        let config = StreamableHttpClientTransportConfig::with_uri(self.endpoint.as_str());
        let transport = StreamableHttpClientTransport::with_client(self.http.clone(), config);
        let opened = ().serve(transport).await.map_err(|error| failed_handshake(&error))?;
        Ok(connection.insert(opened).peer().clone())
    }
}

fn failed_handshake(error: &ClientInitializeError) -> AdapterError {
    match error {
        ClientInitializeError::TransportError { error, .. } if refused_token(error) => {
            AdapterError::TokenRefused
        }
        _ => unreachable(error),
    }
}

fn failed_request(error: &ServiceError) -> AdapterError {
    match error {
        ServiceError::TransportSend(error) if refused_token(error) => AdapterError::TokenRefused,
        _ => unreachable(error),
    }
}

fn unreachable(error: &dyn Error) -> AdapterError {
    warn!(%error, "couldn't reach Tanuki");
    AdapterError::Unreachable
}

fn refused_token(error: &DynamicTransportError) -> bool {
    match error.error.downcast_ref::<StreamableHttpError<reqwest::Error>>() {
        Some(StreamableHttpError::AuthRequired(_)) => true,
        Some(StreamableHttpError::UnexpectedServerResponse(answer)) => answer.starts_with(UNAUTHORIZED),
        _ => false,
    }
}
