use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Dialect {
    First,
    Second,
}

impl Dialect {
    pub const fn negotiate(requested: u16) -> Self {
        if requested >= 2 { Self::Second } else { Self::First }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Greeting {
    pub protocol_version: u16,
}

#[derive(Deserialize)]
pub struct Incoming {
    pub id: Option<Value>,
    pub method: Option<String>,
    #[serde(default)]
    pub params: Value,
    pub result: Option<Value>,
    pub error: Option<Failure>,
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum Outgoing<T> {
    Request { jsonrpc: Version, id: u64, method: &'static str, params: T },
    Notification { jsonrpc: Version, method: &'static str, params: T },
    Answer { jsonrpc: Version, id: Value, result: T },
    Refusal { jsonrpc: Version, id: Value, error: Failure },
}

#[derive(Serialize)]
pub enum Version {
    #[serde(rename = "2.0")]
    JsonRpc,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Failure {
    pub code: i32,
    pub message: String,
}

#[derive(Serialize)]
#[serde(untagged, rename_all_fields = "camelCase")]
pub enum Introduction {
    First {
        protocol_version: u16,
        agent_info: AgentInfo,
        agent_capabilities: AgentCapabilities,
        auth_methods: [(); 0],
    },
    Second {
        protocol_version: u16,
        info: AgentInfo,
        capabilities: Capabilities,
        auth_methods: [(); 0],
    },
}

#[derive(Default, Serialize)]
pub struct Capabilities {
    pub session: SessionSupport,
}

#[derive(Default, Serialize)]
pub struct SessionSupport {
    pub prompt: PromptSupport,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptSupport {
    pub embedded_context: Supported,
}

#[derive(Serialize)]
pub struct AgentInfo {
    pub name: &'static str,
    pub title: &'static str,
    pub version: &'static str,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentCapabilities {
    pub load_session: bool,
    pub prompt_capabilities: PromptCapabilities,
    pub session_capabilities: SessionCapabilities,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptCapabilities {
    pub image: bool,
    pub audio: bool,
    pub embedded_context: bool,
}

#[derive(Default, Serialize)]
pub struct SessionCapabilities {
    pub resume: Supported,
}

#[derive(Default, Serialize)]
pub struct Supported {}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionReference {
    pub session_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Resumption {
    pub session_id: String,
    pub replay_from: Option<Cursor>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Cursor {
    Start,
}

#[derive(Default, Serialize)]
pub struct SessionList {
    pub sessions: [(); 0],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<String>,
    pub config_options: [ConfigOption; 1],
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigOption {
    #[serde(flatten)]
    pub id: OptionId,
    pub name: &'static str,
    pub category: &'static str,
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub current_value: String,
    pub options: Vec<Choice>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub enum OptionId {
    Id(&'static str),
    ConfigId(&'static str),
}

#[derive(Serialize)]
pub struct Choice {
    pub value: String,
    pub name: String,
    pub description: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OptionChange {
    pub session_id: String,
    pub config_id: String,
    pub value: Value,
}

#[derive(Deserialize)]
pub struct Prompt {
    pub prompt: Vec<PromptBlock>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PromptBlock {
    Text {
        text: String,
    },
    ResourceLink {
        name: String,
        uri: String,
    },
    Resource {
        resource: Resource,
    },
    #[serde(other)]
    Unsupported,
}

#[derive(Deserialize)]
pub struct Resource {
    pub uri: String,
    pub text: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptEnd {
    pub stop_reason: StopReason,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptReceipt {
    pub message_id: Uuid,
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    EndTurn,
    Cancelled,
    Error,
}

#[derive(Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum State {
    Running,
    RequiresAction,
    #[serde(rename_all = "camelCase")]
    Idle {
        #[serde(skip_serializing_if = "Option::is_none")]
        stop_reason: Option<StopReason>,
        #[serde(skip_serializing_if = "Option::is_none")]
        error: Option<Failure>,
    },
    Unknown,
}

impl State {
    pub const fn stopped(reason: StopReason) -> Self {
        Self::Idle { stop_reason: Some(reason), error: None }
    }

    pub const fn failed(error: Failure) -> Self {
        Self::Idle { stop_reason: Some(StopReason::Error), error: Some(error) }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionUpdate<'a> {
    pub session_id: &'a str,
    pub update: Update,
}

#[derive(Serialize)]
#[serde(tag = "sessionUpdate", rename_all_fields = "camelCase")]
pub enum Update {
    #[serde(rename = "user_message")]
    UserMessage { message_id: Uuid, content: Value },
    #[serde(rename = "agent_message_chunk")]
    Text {
        #[serde(skip_serializing_if = "Option::is_none")]
        message_id: Option<String>,
        content: Text,
    },
    #[serde(rename = "tool_call")]
    Tool { tool_call_id: String, title: String, kind: &'static str, status: &'static str },
    #[serde(rename = "tool_call_update")]
    ToolProgress {
        tool_call_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        kind: Option<&'static str>,
        status: &'static str,
    },
    #[serde(rename = "state_update")]
    State(State),
    #[serde(rename = "subagent_update")]
    Subagent {
        session_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        state: Option<State>,
    },
    #[serde(rename = "session_message")]
    SessionMessage {
        message_id: Uuid,
        sender_session_id: String,
        recipient_session_id: String,
        content: [Text; 1],
    },
    #[serde(rename = "replay_complete")]
    ReplayComplete,
}

#[derive(Serialize)]
#[serde(tag = "type", rename = "text")]
pub struct Text {
    pub text: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionRequest<'a> {
    pub session_id: &'a str,
    #[serde(flatten)]
    pub question: PermissionQuestion,
    pub options: [PermissionOption; 2],
}

#[derive(Serialize)]
#[serde(untagged, rename_all_fields = "camelCase")]
pub enum PermissionQuestion {
    First { tool_call: ToolCall },
    Second { title: String, subject: PermissionSubject },
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum PermissionSubject {
    ToolCall { tool_call: ToolCall },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Withdrawal {
    pub request_id: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    pub tool_call_id: String,
    pub title: String,
    pub status: &'static str,
    pub content: [ToolContent; 1],
}

#[derive(Serialize)]
#[serde(tag = "type", rename = "content")]
pub struct ToolContent {
    pub content: Text,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionOption {
    pub option_id: &'static str,
    pub name: &'static str,
    pub kind: &'static str,
}

#[derive(Deserialize)]
pub struct PermissionAnswer {
    pub outcome: PermissionOutcome,
}

#[derive(Deserialize)]
#[serde(tag = "outcome", rename_all = "snake_case")]
pub enum PermissionOutcome {
    #[serde(rename_all = "camelCase")]
    Selected {
        option_id: String,
    },
    Cancelled,
}
