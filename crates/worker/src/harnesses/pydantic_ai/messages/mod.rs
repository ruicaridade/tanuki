mod content;
mod parts;
mod transcript;
mod usage;

pub use content::{Binary, UserContent, UserItem, items, plain};
pub use parts::{
    Compaction, Outcome, RequestPart, ResponsePart, RetryPrompt, Text, Thinking, ToolCall, ToolReturn,
    UserPrompt,
};
pub use transcript::transcript;
pub use usage::Tokens;

use chrono::Utc;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ModelMessage {
    Request(ModelRequest),
    Response(Box<ModelResponse>),
}

impl ModelMessage {
    pub fn run(&self) -> Option<&str> {
        match self {
            Self::Request(request) => request.run_id.as_deref(),
            Self::Response(response) => response.run_id.as_deref(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelRequest {
    pub parts: Vec<RequestPart>,
    #[serde(default)]
    pub run_id: Option<String>,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

impl ModelRequest {
    pub fn new(parts: Vec<RequestPart>, run: Option<&str>) -> Self {
        Self {
            parts,
            run_id: run.map(str::to_owned),
            rest: Map::from_iter([("timestamp".to_owned(), now())]),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ModelResponse {
    pub parts: Vec<ResponsePart>,
    #[serde(default)]
    pub usage: Tokens,
    #[serde(default)]
    pub model_name: Option<String>,
    #[serde(default)]
    pub provider_name: Option<String>,
    #[serde(default)]
    pub provider_details: Option<Map<String, Value>>,
    #[serde(default)]
    pub provider_response_id: Option<String>,
    #[serde(default)]
    pub finish_reason: Option<String>,
    #[serde(default)]
    pub run_id: Option<String>,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

impl ModelResponse {
    pub fn calls(&self) -> impl Iterator<Item = &ToolCall> {
        self.parts.iter().filter_map(|part| match part {
            ResponsePart::ToolCall(call) => Some(call),
            _ => None,
        })
    }

    pub fn text(&self) -> String {
        self.parts
            .iter()
            .filter_map(|part| match part {
                ResponsePart::Text(text) => Some(text.content.as_str()),
                _ => None,
            })
            .collect()
    }
}

pub fn now() -> Value {
    Value::from(Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Micros, true))
}
