use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tanuki_protocol::{Image, ToolContent};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", tag = "role")]
pub enum Message {
    User { content: Vec<UserContent> },
    Assistant(AssistantMessage),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AssistantMessage {
    pub content: Vec<AssistantContent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vendor: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", tag = "type")]
pub enum UserContent {
    Text { text: String },
    Image(Image),
    ToolResult(ToolResult),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", tag = "type")]
pub enum AssistantContent {
    Text {
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        vendor: Option<Value>,
    },
    Reasoning {
        text: String,
        #[serde(default, skip_serializing_if = "is_false")]
        redacted: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        vendor: Option<Value>,
    },
    ToolCall(ToolCall),
    Opaque {
        vendor: Value,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolCall {
    pub id: String,
    pub name: String,
    pub arguments: Map<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invalid_arguments: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vendor: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolResult {
    pub call: String,
    pub name: String,
    pub content: Vec<ToolContent>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_error: bool,
}

impl Message {
    pub fn user(text: impl Into<String>) -> Self {
        Self::User { content: vec![UserContent::text(text)] }
    }

    pub fn assistant(text: impl Into<String>) -> Self {
        Self::Assistant(AssistantMessage { content: vec![AssistantContent::text(text)], vendor: None })
    }
}

impl AssistantMessage {
    pub fn tool_calls(&self) -> impl Iterator<Item = &ToolCall> {
        self.content.iter().filter_map(AssistantContent::as_tool_call)
    }
}

impl UserContent {
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text { text: text.into() }
    }
}

impl AssistantContent {
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text { text: text.into(), vendor: None }
    }

    pub fn tool_call(id: impl Into<String>, name: impl Into<String>, arguments: Value) -> Self {
        Self::ToolCall(ToolCall::new(id, name, arguments))
    }

    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text { text, .. } => Some(text),
            Self::Reasoning { .. } | Self::ToolCall(_) | Self::Opaque { .. } => None,
        }
    }

    pub fn as_tool_call(&self) -> Option<&ToolCall> {
        match self {
            Self::ToolCall(call) => Some(call),
            Self::Text { .. } | Self::Reasoning { .. } | Self::Opaque { .. } => None,
        }
    }

    pub fn is_answer(&self) -> bool {
        match self {
            Self::Text { text, .. } => !text.trim().is_empty(),
            Self::ToolCall(_) => true,
            Self::Reasoning { .. } | Self::Opaque { .. } => false,
        }
    }

    pub fn is_blank(&self) -> bool {
        match self {
            Self::Text { text, vendor } => text.trim().is_empty() && vendor.is_none(),
            Self::Reasoning { text, redacted, vendor } => {
                (*redacted || text.trim().is_empty()) && vendor.is_none()
            }
            Self::ToolCall(_) | Self::Opaque { .. } => false,
        }
    }
}

impl ToolCall {
    pub fn new(id: impl Into<String>, name: impl Into<String>, arguments: Value) -> Self {
        let (arguments, invalid_arguments) = match arguments {
            Value::Object(arguments) => (arguments, None),
            Value::Null => (Map::new(), None),
            Value::String(text) => match serde_json::from_str(&text) {
                Ok(arguments) => (arguments, None),
                Err(_) => (Map::new(), Some(text)),
            },
            other => (Map::new(), Some(other.to_string())),
        };

        Self { id: id.into(), name: name.into(), arguments, invalid_arguments, vendor: None }
    }
}

fn is_false(flag: &bool) -> bool {
    !flag
}
