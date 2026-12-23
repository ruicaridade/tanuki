use serde::Deserialize;
use serde_json::Value;
use tanuki_protocol::TurnUsage;

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Incoming {
    Assistant {
        message: AssistantMessage,
    },
    Result(ResultMessage),
    ControlRequest {
        request_id: String,
        request: ControlRequest,
    },
    ControlResponse {
        response: ControlResponse,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
pub struct AssistantMessage {
    pub id: Option<String>,
    pub usage: Option<Counts>,
    #[serde(default)]
    pub content: Vec<Block>,
}

impl AssistantMessage {
    pub fn tool_calls(&self) -> u64 {
        self.content
            .iter()
            .filter(|block| matches!(block, Block::ToolUse))
            .count() as u64
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    ToolUse,
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
pub struct ResultMessage {
    pub subtype: String,
    pub is_error: bool,
    pub num_turns: u64,
    pub session_id: String,
    pub result: Option<String>,
    pub usage: Option<Counts>,
    #[serde(default)]
    pub structured_output: Value,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Counts {
    input_tokens: u64,
    output_tokens: u64,
    cache_read_input_tokens: u64,
    cache_creation_input_tokens: u64,
}

impl Counts {
    pub fn usage(self, requests: u64, tool_calls: u64) -> TurnUsage {
        TurnUsage {
            requests,
            input_tokens: self.input_tokens + self.cache_read_input_tokens + self.cache_creation_input_tokens,
            output_tokens: self.output_tokens,
            cache_read_tokens: self.cache_read_input_tokens,
            cache_write_tokens: self.cache_creation_input_tokens,
            tool_calls,
            cost_usd: None,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "subtype", rename_all = "snake_case")]
pub enum ControlRequest {
    HookCallback {
        input: HookInput,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
pub struct HookInput {
    pub hook_event_name: String,
    pub agent_id: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "subtype", rename_all = "snake_case")]
pub enum ControlResponse {
    Success { request_id: String },
    Error { request_id: String },
}
