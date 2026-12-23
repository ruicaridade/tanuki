use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{UserContent, now};

pub const COMPACTED: &str = "pydantic-ai-harness.compaction.summary.v1";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "part_kind", rename_all = "kebab-case")]
pub enum RequestPart {
    UserPrompt(UserPrompt),
    ToolReturn(ToolReturn),
    Compaction(Compaction),
    RetryPrompt(RetryPrompt),
    #[serde(untagged)]
    Other(Value),
}

impl RequestPart {
    pub fn user(text: impl Into<String>) -> Self {
        Self::UserPrompt(UserPrompt {
            content: UserContent::Text(text.into()),
            rest: Map::from_iter([("timestamp".to_owned(), now())]),
        })
    }

    pub fn summary(text: impl Into<String>) -> Self {
        Self::Compaction(Compaction {
            content: Some(text.into()),
            metadata: Some(Map::from_iter([(COMPACTED.to_owned(), true.into())])),
            rest: Map::new(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UserPrompt {
    pub content: UserContent,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    #[default]
    Success,
    Failed,
    Denied,
    Interrupted,
    Retried,
}

impl Outcome {
    pub const fn is_error(self) -> bool {
        matches!(self, Self::Failed | Self::Retried)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolReturn {
    pub tool_name: String,
    #[serde(default)]
    pub content: Value,
    pub tool_call_id: String,
    #[serde(default)]
    pub outcome: Outcome,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

impl ToolReturn {
    pub fn new(call: &ToolCall, content: Value, outcome: Outcome) -> Self {
        Self {
            tool_name: call.tool_name.clone(),
            content,
            tool_call_id: call.tool_call_id.clone(),
            outcome,
            rest: Map::from_iter([("timestamp".to_owned(), now())]),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Compaction {
    #[serde(default)]
    pub content: Option<String>,
    #[serde(default)]
    pub metadata: Option<Map<String, Value>>,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RetryPrompt {
    pub content: Value,
    #[serde(default)]
    pub tool_name: Option<String>,
    #[serde(default)]
    pub tool_call_id: Option<String>,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "part_kind", rename_all = "kebab-case")]
pub enum ResponsePart {
    Text(Text),
    Thinking(Thinking),
    ToolCall(ToolCall),
    #[serde(untagged)]
    Other(Value),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Text {
    pub content: String,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Thinking {
    pub content: String,
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub signature: Option<String>,
    #[serde(default)]
    pub provider_name: Option<String>,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub tool_name: String,
    #[serde(default)]
    pub args: Value,
    pub tool_call_id: String,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

impl ToolCall {
    pub fn arguments(&self) -> Option<Map<String, Value>> {
        match &self.args {
            Value::Object(arguments) => Some(arguments.clone()),
            Value::Null => Some(Map::new()),
            Value::String(text) if text.trim().is_empty() => Some(Map::new()),
            Value::String(text) => serde_json::from_str(text).ok(),
            _ => None,
        }
    }

    pub fn arguments_text(&self) -> String {
        let arguments = self
            .arguments()
            .unwrap_or_else(|| Map::from_iter([("INVALID_JSON".to_owned(), self.args.clone())]));

        Value::Object(arguments).to_string()
    }
}
