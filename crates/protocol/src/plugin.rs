use std::collections::{BTreeMap, BTreeSet};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

pub const PLUGIN_MANIFEST: &str = "plugin.json";
pub const PLUGIN_HOST_PORT: u16 = 7438;
pub const PROGRAM_ENVIRONMENT: &str = "x-tanuki-environment";
pub const PLUGIN_API_PORT: u16 = 7439;
pub const LARGEST_PLUGIN_MESSAGE: usize = 8 * 1024 * 1024;
pub const LARGEST_BATCH: usize = 100;
pub const LARGEST_BATCH_BYTES: usize = 1024 * 1024;
pub const LISTENER_SIGN_SECONDS: u64 = 15;
pub const LISTENER_SILENCE_SECONDS: u64 = 45;
pub const CONTEXT_META: &str = "tanuki/context";
pub const EVENTS_META: &str = "tanuki/events";
pub const FAILURE_META: &str = "tanuki/failure";

type JsonObject = Map<String, Value>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProgramState {
    Stopped,
    Starting,
    Running,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PluginBot {
    pub id: Uuid,
    pub name: String,
    pub display_name: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginConnection {
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub credential: JsonObject,
    pub settings: JsonObject,
    pub bot_settings: JsonObject,
    #[serde(default)]
    pub bots: Vec<String>,
    #[serde(default)]
    pub others: Vec<OtherConnection>,
    #[serde(default)]
    pub updated_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub assigned_at: Option<DateTime<Utc>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OtherConnection {
    pub name: String,
    pub settings: JsonObject,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginContext {
    pub bot: PluginBot,
    #[serde(default)]
    pub connection: Option<PluginConnection>,
    #[serde(default)]
    pub operation_id: Option<Uuid>,
    #[serde(default)]
    pub origin: Option<PluginOccurrence>,
    #[serde(default)]
    pub speaker_user_id: Option<Uuid>,
    #[serde(default)]
    pub participants: Vec<Uuid>,
    #[serde(default)]
    pub workspace: bool,
    #[serde(default)]
    pub core: Option<CoreAccess>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnOffer {
    #[serde(default)]
    pub instructions: Option<String>,
    #[serde(default)]
    pub tools: Option<Vec<String>>,
    #[serde(default)]
    pub servers: Vec<OfferedServer>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfferedServer {
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub read_prefixes: Vec<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ConnectionCheck {
    pub credential: JsonObject,
    pub settings: JsonObject,
    #[serde(default)]
    pub core: Option<CoreAccess>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct TokenRequest {
    pub context: PluginContext,
    pub server: String,
    #[serde(default)]
    pub refused: Option<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenAnswer {
    #[serde(default)]
    pub token: Option<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct DeliveryRequest {
    pub context: PluginContext,
    pub target: String,
    pub text: String,
    #[serde(default)]
    pub title: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeliveryAnswer {
    #[serde(default)]
    pub arguments: Option<JsonObject>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginEvent {
    #[serde(rename = "type")]
    pub event_type: String,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub data: JsonObject,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occurred_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delay_seconds: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bot_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connection_id: Option<Uuid>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<PluginConversation>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscription_ids: Option<BTreeSet<Uuid>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginFailure {
    pub message: String,
    #[serde(default)]
    pub permanent: bool,
    #[serde(default)]
    pub unwritten: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct CoreAccess {
    pub url: String,
    pub token: String,
    pub public_url: String,
    pub turn_timeout_seconds: u64,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ListenRequest {
    pub listener_id: Uuid,
    pub core: CoreAccess,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum ListenerMessage {
    Alive,
    Batch { id: u64, events: Vec<PluginEvent> },
    Failed { failure: PluginFailure },
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ListenerRenewal {
    pub listener_id: Uuid,
    pub core: CoreAccess,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BatchConfirmation {
    pub listener_id: Uuid,
    pub batch_id: u64,
    #[serde(default)]
    pub refused: Option<PluginFailure>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginConversation {
    pub key: String,
    pub actor_id: String,
    pub memory_actor_id: String,
    #[serde(default)]
    pub author_bot_id: Option<Uuid>,
    pub starts_turn: bool,
    #[serde(default)]
    pub target: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PluginOccurrence {
    pub id: Uuid,
    #[serde(rename = "type")]
    pub event_type: String,
    #[serde(default)]
    pub key: Option<String>,
    pub occurred_at: DateTime<Utc>,
    #[serde(default)]
    pub causation_id: Option<Uuid>,
    #[serde(default)]
    pub correlation_id: Option<Uuid>,
    #[serde(default)]
    pub subscription_ids: Option<BTreeSet<Uuid>>,
    #[serde(default)]
    pub data: JsonObject,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct HookCall {
    pub hook: String,
    pub event: PluginOccurrence,
    pub operation_id: Uuid,
    pub attempt: u32,
    pub final_attempt: bool,
    pub core: CoreAccess,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HookAnswer {
    #[serde(default)]
    pub events: Vec<PluginEvent>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct WebRequest {
    pub method: String,
    pub path: String,
    #[serde(default)]
    pub route: Option<String>,
    #[serde(default)]
    pub parameters: BTreeMap<String, String>,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    #[serde(default)]
    pub body_base64: String,
    #[serde(default)]
    pub user: Option<PluginUser>,
    #[serde(default)]
    pub bot: Option<PluginBot>,
    pub core: CoreAccess,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WebAnswer {
    pub status: u16,
    #[serde(default)]
    pub headers: Vec<(String, String)>,
    #[serde(default)]
    pub body_base64: String,
    #[serde(default)]
    pub events: Vec<PluginEvent>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PluginUser {
    pub id: Uuid,
    pub email: String,
    pub admin: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ComposeRequest {
    pub event: PluginOccurrence,
    pub bot: PluginBot,
    pub core: CoreAccess,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComposeAnswer {
    #[serde(default)]
    pub input: Option<ComposedTurn>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComposedTurn {
    pub context: String,
    pub text: String,
    #[serde(default = "yes")]
    pub steerable: bool,
    #[serde(default)]
    pub addressed: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct EventQuestion {
    pub event: PluginOccurrence,
    #[serde(default)]
    pub bot: Option<PluginBot>,
    pub core: CoreAccess,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InitiatorAnswer {
    #[serde(default)]
    pub known: bool,
    #[serde(default)]
    pub user_id: Option<Uuid>,
    #[serde(default)]
    pub identity: Option<PluginIdentity>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginIdentity {
    pub external_id: String,
    pub email: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelatedAnswer {
    #[serde(default)]
    pub event_id: Option<Uuid>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConversationAnswer {
    #[serde(default)]
    pub conversation: Option<PluginConversation>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct SubscriptionCheck {
    pub bot: PluginBot,
    pub subscription: JsonObject,
    pub core: CoreAccess,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubscriptionAnswer {
    #[serde(default)]
    pub refused: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplyStep {
    PostMessage,
    EndTurn,
    PostNotice,
    MarkHopLimit,
    RefuseAccess,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ReplyRequest {
    pub step: ReplyStep,
    pub event: PluginOccurrence,
    pub origin: PluginOccurrence,
    pub operation_id: Uuid,
    pub final_attempt: bool,
    pub core: CoreAccess,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplyAnswer {
    #[serde(default)]
    pub told: bool,
    #[serde(default)]
    pub events: Vec<PluginEvent>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ChannelRequest {
    pub bot: PluginBot,
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub source: Option<PluginOccurrence>,
    pub core: CoreAccess,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginChannel {
    pub target: String,
    pub label: String,
    pub conversation_key: String,
    pub memory_actor_id: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChannelsAnswer {
    #[serde(default)]
    pub channels: Vec<PluginChannel>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OpenAnswer {
    #[serde(default)]
    pub channel: Option<PluginOpenedChannel>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginOpenedChannel {
    pub target: String,
    pub arguments: JsonObject,
    #[serde(default)]
    pub requirements: JsonObject,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct PostRequest {
    pub target: String,
    pub message: PluginOccurrence,
    pub operation_id: Uuid,
    pub final_attempt: bool,
    pub core: CoreAccess,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ResolveRequest {
    pub context: PluginContext,
    pub tool: String,
    #[serde(default)]
    pub arguments: JsonObject,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolveAnswer {
    #[serde(default)]
    pub resolved: Option<ResolvedTool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolvedTool {
    #[serde(default)]
    pub permission: Option<PluginPermission>,
    pub arguments: JsonObject,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginPermission {
    pub name: String,
    pub description: String,
    pub external_write: bool,
    pub read_only: bool,
    #[serde(default)]
    pub group: Option<PluginPermissionGroup>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginPermissionGroup {
    pub name: String,
    pub at_most: ToolDecision,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolDecision {
    Allow,
    Approval,
    Deny,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConnectionAssignment {
    pub binding: ConnectionVersion,
    pub settings: JsonObject,
    pub bot_settings: JsonObject,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConnectionVersion {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub id: Uuid,
    pub updated_at: DateTime<Utc>,
    pub connection_updated_at: DateTime<Utc>,
}

fn yes() -> bool {
    true
}
