use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;
use uuid::Uuid;

use crate::error::{Failure, Result};
use crate::event::{EventSink, Occurrence, On};
use crate::events::{BotTurnRequested, TurnDelivery};
use crate::models::Bot;
use crate::schema::access::BotAccessLevel;
use crate::schema::permission::ToolPermission;
use crate::schema::{JsonObject, result_schema, schema};
use crate::services::{DeliveryCheck, WorkspaceError, WorkspaceFiles};
use crate::turn::TurnWorkspace;

pub use tanuki_macros::tools;

pub const CORE: &str = "tanuki";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ToolGrant {
    BotBuilder,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolScope {
    Always,
    Event,
    Origin,
    Connected,
    Reply,
    Task,
}

#[derive(Debug, thiserror::Error, Failure)]
pub enum ToolError {
    #[error("no tool is named {name:?}")]
    Unknown { name: String },
}

#[schema]
pub struct NoInput {}

#[derive(Clone, Debug)]
pub struct ToolSpec {
    pub name: &'static str,
    pub previous_name: Option<&'static str>,
    pub description: String,
    pub scope: ToolScope,
    pub level: BotAccessLevel,
    pub external_write: bool,
    pub read_only: bool,
    pub confirm: bool,
    pub requires_workspace: bool,
    pub input_schema: Value,
    pub output_schema: fn() -> Value,
}

impl ToolSpec {
    pub fn permission(&self) -> ToolPermission {
        ToolPermission {
            external_write: self.external_write,
            read_only: self.read_only,
            confirm: self.confirm,
            ..ToolPermission::new(self.name, self.description.clone()).level(self.level)
        }
    }

    pub fn offered(&self, plugin: &str, context: &ToolContext) -> bool {
        let in_scope = match self.scope {
            ToolScope::Always => true,
            ToolScope::Event => context.origin.is_some(),
            ToolScope::Origin => context.origin_plugin.as_deref() == Some(plugin),
            ToolScope::Connected => context.connected.contains(plugin),
            ToolScope::Reply => context.replies(),
            ToolScope::Task => context.works_on_task(),
        };

        in_scope && (!self.requires_workspace || context.workspace.is_some())
    }
}

pub trait DeclaredTools {
    fn declared() -> &'static [ToolSpec];

    fn permissions() -> Vec<ToolPermission> {
        Self::declared().iter().map(ToolSpec::permission).collect()
    }
}

pub struct FurtherCheck {
    pub delivery: DeliveryCheck,
    pub refusal: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ResolvedCall {
    pub permission: ToolPermission,
    pub arguments: JsonObject,
}

impl ResolvedCall {
    pub fn new(permission: ToolPermission, input: &impl Serialize) -> Result<Self> {
        Ok(Self { permission, arguments: serde_json::from_value(serde_json::to_value(input)?)? })
    }
}

#[async_trait]
pub trait Toolset: Send + Sync {
    fn plugin(&self) -> &'static str;

    fn grant(&self) -> Option<ToolGrant>;

    fn specs(&self) -> &'static [ToolSpec];

    async fn call(&self, context: &ToolContext, name: &str, arguments: Value) -> Result<ToolOutput>;

    async fn further_checks(
        &self,
        _context: &ToolContext,
        _name: &str,
        _arguments: Value,
    ) -> Result<Vec<FurtherCheck>> {
        Ok(Vec::new())
    }

    async fn resolve(
        &self,
        _context: &ToolContext,
        _name: &str,
        _arguments: Value,
    ) -> Result<Option<ResolvedCall>> {
        Ok(None)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolImage {
    pub data: Vec<u8>,
    pub media_type: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum ToolOutput {
    Text(String),
    Image(ToolImage),
}

pub trait IntoOutput {
    fn schema() -> Value;

    fn into_output(self) -> Result<ToolOutput>;
}

impl<T: Serialize + JsonSchema> IntoOutput for T {
    fn schema() -> Value {
        result_schema::<T>()
    }

    fn into_output(self) -> Result<ToolOutput> {
        Ok(ToolOutput::Text(serde_json::to_string(&self)?))
    }
}

impl IntoOutput for ToolImage {
    fn schema() -> Value {
        Value::Bool(false)
    }

    fn into_output(self) -> Result<ToolOutput> {
        Ok(ToolOutput::Image(self))
    }
}

#[derive(Clone)]
pub struct Participants(Arc<Mutex<Vec<Option<Uuid>>>>);

impl Participants {
    pub fn new(initiator: Option<Uuid>) -> Self {
        Self(Arc::new(Mutex::new(vec![initiator])))
    }

    pub fn join(&self, user_ids: impl IntoIterator<Item = Option<Uuid>>) {
        let mut joined = self.0.lock().unwrap_or_else(PoisonError::into_inner);

        for user_id in user_ids {
            if !joined.contains(&user_id) {
                joined.push(user_id);
            }
        }
    }

    pub fn all(&self) -> Vec<Option<Uuid>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

#[derive(Clone)]
pub struct ToolContext {
    pub bot: Arc<Bot>,
    pub session_id: String,
    pub actor_id: String,
    pub memory_actor_id: String,
    pub initiator_user_id: Option<Uuid>,
    pub participants: Participants,
    pub origin: Option<Occurrence>,
    pub origin_plugin: Option<String>,
    pub connected: Arc<HashSet<String>>,
    pub events: EventSink,
    pub workspace: Option<Arc<TurnWorkspace>>,
    pub operation_id: Option<Uuid>,
    pub workflow_id: Option<String>,
}

impl ToolContext {
    pub fn files(&self) -> Result<&dyn WorkspaceFiles> {
        match &self.workspace {
            Some(workspace) => Ok(&**workspace),
            None => Err(WorkspaceError::Missing.into()),
        }
    }

    pub fn request(&self) -> Option<On<BotTurnRequested>> {
        self.events.cause()?.on()
    }

    pub fn replies(&self) -> bool {
        self.request().is_some_and(|request| request.turn.delivery == TurnDelivery::Origin)
    }

    pub fn works_on_task(&self) -> bool {
        self.request().is_some_and(|request| request.turn.task_id.is_some())
    }

    pub fn speaker_user_id(&self) -> Option<Uuid> {
        (self.participants.all() == [self.initiator_user_id]).then_some(self.initiator_user_id).flatten()
    }
}
