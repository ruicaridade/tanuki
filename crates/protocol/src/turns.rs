use std::iter::Sum;
use std::ops::Add;

use rust_decimal::Decimal;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use utoipa::ToSchema;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct TurnUsage {
    pub requests: u64,
    pub input_tokens: u64,
    pub cache_read_tokens: u64,
    pub cache_write_tokens: u64,
    pub output_tokens: u64,
    pub cost_usd: Option<Decimal>,
    #[serde(default)]
    pub tool_calls: u64,
}

impl TurnUsage {
    pub const ZERO: Self = Self {
        requests: 0,
        input_tokens: 0,
        cache_read_tokens: 0,
        cache_write_tokens: 0,
        output_tokens: 0,
        cost_usd: Some(Decimal::ZERO),
        tool_calls: 0,
    };
}

impl Add for TurnUsage {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self {
            requests: self.requests + other.requests,
            input_tokens: self.input_tokens + other.input_tokens,
            cache_read_tokens: self.cache_read_tokens + other.cache_read_tokens,
            cache_write_tokens: self.cache_write_tokens + other.cache_write_tokens,
            output_tokens: self.output_tokens + other.output_tokens,
            cost_usd: self
                .cost_usd
                .zip(other.cost_usd)
                .map(|(left, right)| left + right),
            tool_calls: self.tool_calls + other.tool_calls,
        }
    }
}

impl Sum for TurnUsage {
    fn sum<I: Iterator<Item = Self>>(entries: I) -> Self {
        entries.fold(Self::ZERO, Add::add)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum MessageRole {
    Request,
    Response,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct MessagePart {
    pub text: String,
    #[serde(default)]
    pub tool: Option<String>,
}

impl MessagePart {
    pub fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tool: None,
        }
    }

    pub fn tool(tool: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tool: Some(tool.into()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct HarnessMessage {
    pub role: MessageRole,
    pub parts: Vec<MessagePart>,
    pub raw: Value,
}

impl HarnessMessage {
    pub fn text(role: MessageRole, text: impl Into<String>) -> Self {
        let text = text.into();
        Self {
            role,
            raw: Value::String(text.clone()),
            parts: vec![MessagePart::text(text)],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct HarnessResult {
    pub output: String,
    pub usage: TurnUsage,
    #[serde(default)]
    pub messages: Vec<HarnessMessage>,
    #[serde(default)]
    pub state: Value,
}
