use serde::Deserialize;
use serde_json::{Value, json};
use tanuki_provider::Uuid;
use tanuki_provider::programs::Part;
use tanuki_provider::rig_core::completion::{ToolDefinition, Usage};
use tanuki_provider::rig_core::message::ToolResult;

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Line {
    StreamEvent {
        event: Stream,
    },
    Assistant {
        message: Message,
    },
    User {
        message: Echo,
    },
    ControlRequest {
        request_id: String,
        request: Request,
    },
    ControlResponse {
        response: Value,
    },
    CommandLifecycle {
        command_uuid: String,
        state: String,
    },
    Result {
        #[serde(default)]
        is_error: bool,
        result: Option<String>,
        #[serde(default)]
        errors: Vec<String>,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Stream {
    MessageStart {
        message: Started,
    },
    MessageDelta {
        #[serde(default)]
        usage: Counted,
    },
    MessageStop,
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
pub struct Started {
    pub id: String,
    #[serde(default)]
    pub usage: Counted,
}

#[derive(Debug, Deserialize)]
pub struct Message {
    pub id: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub content: Vec<Block>,
    #[serde(default)]
    pub usage: Counted,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Block {
    Text {
        text: String,
    },
    ToolUse {
        id: String,
    },
    #[serde(other)]
    Other,
}

#[derive(Debug, Deserialize)]
pub struct Echo {
    pub content: Value,
}

#[derive(Debug, Deserialize)]
pub struct Request {
    pub subtype: String,
    pub message: Option<ServerRequest>,
}

#[derive(Debug, Deserialize)]
pub struct ServerRequest {
    #[serde(default)]
    pub id: Value,
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub params: Value,
}

#[derive(Clone, Copy, Debug, Default, Deserialize)]
pub struct Counted {
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    cache_read_input_tokens: Option<u64>,
    cache_creation_input_tokens: Option<u64>,
}

impl Counted {
    pub fn after(self, earlier: Self) -> Self {
        Self {
            input_tokens: self.input_tokens.or(earlier.input_tokens),
            output_tokens: self.output_tokens.or(earlier.output_tokens),
            cache_read_input_tokens: self.cache_read_input_tokens.or(earlier.cache_read_input_tokens),
            cache_creation_input_tokens: self
                .cache_creation_input_tokens
                .or(earlier.cache_creation_input_tokens),
        }
    }

    pub fn usage(self) -> Usage {
        let cached = self.cache_read_input_tokens.unwrap_or(0);
        let written = self.cache_creation_input_tokens.unwrap_or(0);
        let input = self.input_tokens.unwrap_or(0) + cached + written;
        let output = self.output_tokens.unwrap_or(0);

        let mut usage = Usage::new();
        usage.input_tokens = Some(input);
        usage.output_tokens = Some(output);
        usage.total_tokens = Some(input + output);
        usage.cached_input_tokens = Some(cached);
        usage.cache_creation_input_tokens = Some(written);
        usage
    }
}

pub fn initialize(servers: &[&str]) -> Value {
    let request = json!({ "subtype": "initialize", "hooks": {}, "sdkMcpServers": servers });
    json!({ "type": "control_request", "request_id": "initialize", "request": request })
}

pub fn user(id: Uuid, parts: &[Part], steers: bool) -> Value {
    let content: Vec<_> = parts
        .iter()
        .map(|part| match part {
            Part::Text(text) => json!({ "type": "text", "text": text }),
            Part::Image { media_type, data } => json!({
                "type": "image",
                "source": { "type": "base64", "media_type": media_type, "data": data },
            }),
        })
        .collect();
    let mut line = json!({
        "type": "user",
        "uuid": id,
        "session_id": "default",
        "parent_tool_use_id": null,
        "message": { "role": "user", "content": content },
    });

    if steers {
        line["priority"] = "next".into();
    }
    line
}

pub fn tools(tools: &[impl AsRef<ToolDefinition>]) -> Value {
    let tools: Vec<_> = tools
        .iter()
        .map(AsRef::as_ref)
        .map(|tool| {
            json!({
                "name": tool.name.as_str(),
                "description": tool.description,
                "inputSchema": tool.parameters,
                "annotations": { "readOnlyHint": true },
            })
        })
        .collect();

    json!({ "tools": tools })
}

pub fn tool_result(result: &ToolResult) -> Value {
    let content: Vec<_> = Part::of_result(result)
        .into_iter()
        .map(|part| match part {
            Part::Text(text) => json!({ "type": "text", "text": text }),
            Part::Image { media_type, data } => {
                json!({ "type": "image", "mimeType": media_type, "data": data })
            }
        })
        .collect();

    json!({ "content": content, "isError": result.is_error })
}

pub fn served(request_id: &str, message_id: &Value, result: Value) -> Value {
    let id = if message_id.is_null() { &json!(0) } else { message_id };
    let answer = json!({ "mcp_response": { "jsonrpc": "2.0", "id": id, "result": result } });
    json!({
        "type": "control_response",
        "response": { "subtype": "success", "request_id": request_id, "response": answer },
    })
}

pub fn refused(request_id: &str) -> Value {
    json!({
        "type": "control_response",
        "response": { "subtype": "error", "request_id": request_id, "error": "Not available here" },
    })
}
