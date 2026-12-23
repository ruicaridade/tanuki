use serde::Deserialize;
use serde_json::Value;
use tanuki_protocol::TurnUsage;

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Incoming {
    Assistant {
        message: AssistantMessage,
        #[serde(default)]
        parent_tool_use_id: Option<String>,
    },
    User {
        message: UserMessage,
        #[serde(default)]
        parent_tool_use_id: Option<String>,
    },
    StreamEvent {
        event: StreamEvent,
        #[serde(default)]
        parent_tool_use_id: Option<String>,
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
        self.content.iter().filter(|block| matches!(block, Block::ToolUse { .. })).count() as u64
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    ToolUse {
        #[serde(default)]
        id: String,
        #[serde(default)]
        name: String,
        #[serde(default)]
        input: Value,
    },
    ToolResult {
        #[serde(default)]
        tool_use_id: String,
        #[serde(default)]
        is_error: Option<bool>,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
pub struct UserMessage {
    #[serde(default)]
    content: Value,
}

impl UserMessage {
    pub fn blocks(self) -> Vec<Block> {
        serde_json::from_value(self.content).unwrap_or_default()
    }
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum StreamEvent {
    ContentBlockStart,
    ContentBlockDelta {
        delta: Delta,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Delta {
    TextDelta {
        text: String,
    },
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

impl ResultMessage {
    pub fn answers_nothing(&self) -> bool {
        !self.is_error
            && self.num_turns == 0
            && self.structured_output.is_null()
            && self.result.as_deref().is_none_or(str::is_empty)
    }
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
