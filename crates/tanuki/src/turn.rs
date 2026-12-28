use std::collections::HashMap;
use std::num::NonZeroU32;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::Duration;

use async_trait::async_trait;
use axum::http::Method;
use bytes::Bytes;
use futures::future::BoxFuture;
use rust_decimal::Decimal;
use secrecy::SecretString;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::time::{Instant, sleep};
use url::form_urlencoded::Serializer;
use uuid::Uuid;

use crate::checkpoints::Journal;
use crate::error::{Failure, Result};
use crate::event::Occurrence;
use crate::plugin::{CatalogEntry, ComputerUse};
use crate::protocol::{ComputerReadiness, HarnessMessage, TurnUsage};
use crate::schema::mcp::{McpRequest, McpResponse, McpResult};
use crate::schema::permission::{ArgumentRule, EnforcedValue};
use crate::schema::turn::OutputType;
use crate::schema::{JsonObject, json_schema, parse};
use crate::services::{Computer, ComputerReply, ComputerRequest, WorkspaceError, WorkspaceFiles};
use crate::skills::SkillLibrary;
use crate::tool::{ToolContext, Toolset};

const WAKE_LIMIT: Duration = Duration::from_secs(90);
const WAKE_PAUSE: Duration = Duration::from_secs(1);

pub type Prepare =
    Arc<dyn for<'a> Fn(&'a dyn WorkspaceFiles) -> BoxFuture<'a, Result<Option<String>>> + Send + Sync>;
pub type Finish = Box<dyn FnOnce(Arc<[HarnessMessage]>) -> BoxFuture<'static, Result> + Send>;
pub type Steer = Arc<dyn Fn() -> BoxFuture<'static, Result<Steering>> + Send + Sync>;
pub type Lookup = Arc<dyn Fn(String) -> BoxFuture<'static, Result<ResourceFact>> + Send + Sync>;
pub type ReceiptOf = Arc<dyn Fn(&JsonObject, &McpResult) -> Result<Occurrence> + Send + Sync>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Steering {
    pub texts: Vec<String>,
    pub ended: bool,
}

#[derive(Clone)]
pub enum ServerToken {
    None,
    Fixed(SecretString),
    Issued(Arc<dyn TokenIssuer>),
}

#[async_trait]
pub trait TokenIssuer: Send + Sync {
    async fn issue(&self) -> Result<SecretString>;

    async fn forget(&self, refused: &SecretString);
}

#[derive(Clone)]
pub struct McpServer {
    pub url: String,
    pub prefix: String,
    pub token: ServerToken,
    pub headers: Vec<(String, String)>,
    pub client: Option<reqwest::Client>,
    pub constraints: Vec<ArgumentRule>,
    pub read_prefixes: Vec<String>,
    pub tools: Option<Vec<String>>,
}

impl McpServer {
    pub fn new(url: impl Into<String>, prefix: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            prefix: prefix.into(),
            token: ServerToken::None,
            headers: Vec::new(),
            client: None,
            constraints: Vec::new(),
            read_prefixes: Vec::new(),
            tools: None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ResourceFact {
    pub identity: String,
    pub scope: String,
    pub additional_scopes: Vec<String>,
}

#[derive(Clone)]
pub struct ResourceRule {
    pub argument: String,
    pub lookup: Lookup,
    pub values: Option<Vec<String>>,
    pub different_from: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SubscriptionRule {
    pub event_type: String,
    pub group: String,
    pub target: String,
}

#[derive(Clone, Copy)]
pub struct InputModel {
    pub schema: fn() -> Value,
    pub normalize: fn(JsonObject) -> Result<JsonObject>,
}

impl InputModel {
    pub fn of<T>() -> Self
    where
        T: schemars::JsonSchema + Serialize + DeserializeOwned + garde::Validate<Context = ()>,
    {
        Self {
            schema: json_schema::<T>,
            normalize: |arguments| {
                let input: T = parse(arguments.into())?;
                let mut normalized: JsonObject = serde_json::from_value(serde_json::to_value(input)?)?;
                normalized.retain(|_, value| !value.is_null());
                Ok(normalized)
            },
        }
    }
}

#[derive(Clone, Default)]
pub struct ToolRequirements {
    pub input: Option<InputModel>,
    pub constraints: Vec<ArgumentRule>,
    pub enforced: HashMap<String, EnforcedValue>,
    pub resource: Option<ResourceRule>,
    pub subscription: Option<SubscriptionRule>,
    pub receipt: Option<ReceiptOf>,
}

#[derive(Default)]
pub struct PluginTurn {
    pub requirements: HashMap<String, ToolRequirements>,
    pub tools: Vec<Arc<dyn Toolset>>,
    pub servers: Vec<McpServer>,
    pub instructions: Option<String>,
    pub skills: Vec<SkillLibrary>,
    pub prepare: Option<Prepare>,
    pub finish: Option<Finish>,
    pub release: Option<BoxFuture<'static, Result>>,
}

impl PluginTurn {
    pub fn tool(mut self, toolset: Arc<dyn Toolset>) -> Self {
        self.tools.push(toolset);
        self
    }

    pub fn server(mut self, server: McpServer) -> Self {
        self.servers.push(server);
        self
    }

    pub fn instructions(mut self, instructions: impl Into<String>) -> Self {
        self.instructions = Some(instructions.into());
        self
    }

    pub fn require(mut self, tool: impl Into<String>, requirements: ToolRequirements) -> Self {
        self.requirements.insert(tool.into(), requirements);
        self
    }

    pub fn on_prepare(
        mut self,
        prepare: impl for<'a> Fn(&'a dyn WorkspaceFiles) -> BoxFuture<'a, Result<Option<String>>>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        self.prepare = Some(Arc::new(prepare));
        self
    }

    pub fn on_finish<F>(mut self, finish: impl FnOnce(Arc<[HarnessMessage]>) -> F + Send + 'static) -> Self
    where
        F: Future<Output = Result> + Send + 'static,
    {
        self.finish = Some(Box::new(move |messages| Box::pin(finish(messages))));
        self
    }

    pub fn on_release(mut self, release: impl Future<Output = Result> + Send + 'static) -> Self {
        self.release = Some(Box::pin(release));
        self
    }
}

#[derive(Default)]
pub struct TurnWorkspace {
    computer: OnceLock<Arc<dyn Computer>>,
    wanted: OnceLock<ComputerUse>,
}

pub struct KeepingExisting<'a>(pub &'a TurnWorkspace);

impl TurnWorkspace {
    pub fn open(&self, computer: Arc<dyn Computer>, wanted: ComputerUse) {
        let _ = self.computer.set(computer);
        let _ = self.wanted.set(wanted);
    }

    pub fn wanted(&self) -> Option<ComputerUse> {
        self.wanted.get().copied()
    }

    async fn store(&self, path: &str, data: Bytes, keep: bool) -> Result {
        let target = Serializer::for_suffix("files?".to_owned(), "files?".len())
            .append_pair("path", path)
            .append_pair("keep", if keep { "true" } else { "false" })
            .finish();
        let request = ComputerRequest { method: Method::PUT, path: target, body: data };
        self.ask(path, request).await?;
        Ok(())
    }

    async fn ask(&self, path: &str, request: ComputerRequest) -> Result<Bytes> {
        let reply = self.send(request).await?;

        if !reply.status.is_success() {
            let reason = String::from_utf8_lossy(&reply.body).into_owned();
            return Err(WorkspaceError::File { path: path.to_owned(), reason }.into());
        }

        Ok(reply.body)
    }

    pub async fn send(&self, request: ComputerRequest) -> Result<ComputerReply> {
        let computer = self.computer.get().ok_or(WorkspaceError::Missing)?;
        let deadline = Instant::now() + WAKE_LIMIT;

        loop {
            let problem = match computer.wake().await? {
                ComputerReadiness::Ready => match computer.send(request.clone()).await {
                    Err(error) if matches!(error.find(), Some(WorkspaceError::Asleep)) => {
                        "the computer doesn't answer"
                    }
                    reply => return reply,
                },
                ComputerReadiness::Refused { reason } => {
                    return Err(WorkspaceError::Unavailable { reason }.into());
                }
                ComputerReadiness::Starting | ComputerReadiness::Waiting => "the computer is still starting",
            };

            if Instant::now() > deadline {
                let reason = format!("{problem}; try again in a minute");
                return Err(WorkspaceError::Unavailable { reason }.into());
            }
            sleep(WAKE_PAUSE).await;
        }
    }
}

#[async_trait]
impl WorkspaceFiles for TurnWorkspace {
    async fn read(&self, path: &str, limit: usize) -> Result<Bytes> {
        let wanted = Serializer::for_suffix("files?".to_owned(), "files?".len())
            .append_pair("path", path)
            .append_pair("limit", &limit.to_string())
            .finish();
        let request = ComputerRequest { method: Method::GET, path: wanted, body: Bytes::new() };
        self.ask(path, request).await
    }

    async fn write(&self, path: &str, data: Bytes) -> Result {
        self.store(path, data, false).await
    }
}

#[async_trait]
impl WorkspaceFiles for KeepingExisting<'_> {
    async fn read(&self, path: &str, limit: usize) -> Result<Bytes> {
        self.0.read(path, limit).await
    }

    async fn write(&self, path: &str, data: Bytes) -> Result {
        self.0.store(path, data, true).await
    }
}

#[derive(Debug, thiserror::Error, Failure)]
#[error("{reason}")]
#[failure(name = "ControlStoppedError")]
pub struct ControlStopped {
    pub reason: String,
}

impl ControlStopped {
    pub fn new(reason: impl Into<String>) -> Self {
        Self { reason: reason.into() }
    }
}

#[async_trait]
pub trait Budget: Send + Sync {
    async fn check(&self) -> Result;

    async fn reserve(&self) -> Result<Option<Uuid>>;

    async fn settle(&self, charge_id: Uuid, cost: Option<Decimal>) -> Result;
}

#[async_trait]
pub trait ToolServer: Send + Sync {
    async fn answer(&self, request: McpRequest) -> Result<Option<McpResponse>>;
}

#[derive(Default)]
pub struct UsageLedger(Mutex<Ledger>);

#[derive(Clone, Default)]
pub struct Ledger {
    pub fresh: Vec<TurnUsage>,
    pub restored: Vec<TurnUsage>,
}

impl UsageLedger {
    pub fn entries(&self) -> Ledger {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn report(&self, usage: TurnUsage, restored: bool) {
        let mut ledger = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if restored { ledger.restored.push(usage) } else { ledger.fresh.push(usage) }
    }
}

pub struct HarnessTurn {
    pub context: ToolContext,
    pub computer: Option<Arc<dyn Computer>>,
    pub model: CatalogEntry,
    pub instructions: String,
    pub text: String,
    pub journal: Arc<Journal>,
    pub budget: Arc<dyn Budget>,
    pub tools: Arc<dyn ToolServer>,
    pub timeout: Duration,
    pub request_limit: NonZeroU32,
    pub isolated: bool,
    pub live: bool,
    pub sends_messages: bool,
    pub output: Option<Arc<OutputType>>,
    pub steer: Option<Steer>,
    pub state: Value,
    pub skills: Vec<SkillLibrary>,
    pub prepare: Vec<Prepare>,
    pub usage: UsageLedger,
}

impl HarnessTurn {
    pub fn continued(&self, text: impl Into<String>, state: Value) -> Self {
        Self {
            context: self.context.clone(),
            model: self.model.clone(),
            instructions: self.instructions.clone(),
            text: text.into(),
            journal: self.journal.clone(),
            budget: self.budget.clone(),
            tools: self.tools.clone(),
            timeout: self.timeout,
            request_limit: self.request_limit,
            isolated: self.isolated,
            live: self.live,
            sends_messages: self.sends_messages,
            computer: self.computer.clone(),
            output: self.output.clone(),
            steer: self.steer.clone(),
            state,
            skills: self.skills.clone(),
            prepare: Vec::new(),
            usage: UsageLedger::default(),
        }
    }

    pub fn report_usage(&self, usage: TurnUsage, step: Option<&str>) {
        let restored = step.is_some_and(|step| self.journal.recorded(step).is_some());
        self.usage.report(usage, restored);
    }
}
