use std::ops::AddAssign;
use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::ModelError;
use crate::message::{AssistantContent, AssistantMessage, Message};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    pub parameters: Value,
    #[serde(default, skip_serializing_if = "ToolAnnotations::is_empty")]
    pub annotations: ToolAnnotations,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ToolAnnotations {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_only_hint: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub destructive_hint: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub idempotent_hint: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_world_hint: Option<bool>,
}

impl ToolAnnotations {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Debug, Default)]
pub struct ChatRequest {
    pub instructions: String,
    pub messages: Vec<Arc<Message>>,
    pub tools: Vec<Arc<ToolDefinition>>,
    pub max_output_tokens: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatReply {
    pub content: Vec<AssistantContent>,
    pub usage: Usage,
    pub stop: Stop,
    pub vendor: Option<Value>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stop {
    #[default]
    Finished,
    OutOfTokens,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub input_tokens: Option<u64>,
    pub cache_read_tokens: Option<u64>,
    pub cache_write_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
}

impl AddAssign for Usage {
    fn add_assign(&mut self, other: Self) {
        let add = |known: &mut Option<u64>, more: Option<u64>| {
            if let Some(more) = more {
                *known = Some(known.unwrap_or_default() + more);
            }
        };

        add(&mut self.input_tokens, other.input_tokens);
        add(&mut self.cache_read_tokens, other.cache_read_tokens);
        add(&mut self.cache_write_tokens, other.cache_write_tokens);
        add(&mut self.output_tokens, other.output_tokens);
    }
}

impl ChatReply {
    pub fn is_answer(&self) -> bool {
        self.content.iter().any(AssistantContent::is_answer)
    }

    pub fn message(self) -> Message {
        Message::Assistant(AssistantMessage { content: self.content, vendor: self.vendor })
    }
}

#[async_trait]
pub trait Chat: Send + Sync {
    async fn ask(&self, request: ChatRequest) -> Result<ChatReply, ModelError>;
}
