use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const VERSION: u16 = 1;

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

#[derive(Debug, Deserialize, Serialize)]
pub struct Failure {
    pub code: i32,
    pub message: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Introduction {
    pub protocol_version: u16,
    pub agent_info: AgentInfo,
    pub agent_capabilities: AgentCapabilities,
    pub auth_methods: [(); 0],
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
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub current_value: String,
    pub options: Vec<Choice>,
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
#[serde(rename_all = "camelCase")]
pub struct Prompt {
    pub session_id: String,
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
#[serde(rename_all = "snake_case")]
pub enum StopReason {
    EndTurn,
    Cancelled,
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
    #[serde(rename = "agent_message_chunk")]
    Text { content: Text },
    #[serde(rename = "tool_call")]
    Tool { tool_call_id: String, title: String, kind: &'static str, status: &'static str },
    #[serde(rename = "tool_call_update")]
    ToolProgress { tool_call_id: String, title: String, status: &'static str },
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
    pub tool_call: ToolCall,
    pub options: [PermissionOption; 2],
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
