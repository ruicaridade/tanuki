use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use tanuki_protocol::TurnUsage;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tokens {
    pub input_tokens: u64,
    pub cache_write_tokens: u64,
    pub cache_read_tokens: u64,
    pub output_tokens: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requests: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_calls: Option<u64>,
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

impl From<Tokens> for TurnUsage {
    fn from(tokens: Tokens) -> Self {
        Self {
            requests: tokens.requests.unwrap_or_default(),
            input_tokens: tokens.input_tokens,
            cache_read_tokens: tokens.cache_read_tokens,
            cache_write_tokens: tokens.cache_write_tokens,
            output_tokens: tokens.output_tokens,
            tool_calls: tokens.tool_calls.unwrap_or_default(),
            cost_usd: None,
        }
    }
}

impl From<TurnUsage> for Tokens {
    fn from(usage: TurnUsage) -> Self {
        Self {
            input_tokens: usage.input_tokens,
            cache_write_tokens: usage.cache_write_tokens,
            cache_read_tokens: usage.cache_read_tokens,
            output_tokens: usage.output_tokens,
            requests: Some(usage.requests),
            tool_calls: Some(usage.tool_calls),
            rest: Map::new(),
        }
    }
}
