use std::sync::Arc;

use serde_json::Value;

use crate::error::Result;
use crate::protocol::TurnUsage;
use crate::schema::{json_schema, parse};

#[derive(Clone)]
pub struct OutputType {
    pub schema: fn() -> Value,
    pub check: fn(Value) -> Result,
}

impl OutputType {
    pub fn of<T>() -> Self
    where
        T: schemars::JsonSchema + serde::de::DeserializeOwned + garde::Validate<Context = ()>,
    {
        Self { schema: json_schema::<T>, check: |value| parse::<T>(value).map(drop) }
    }
}

#[derive(Clone)]
pub struct TurnInput {
    pub context: String,
    pub text: String,
    pub steerable: bool,
    pub addressed: bool,
    pub model_id: Option<String>,
    pub output: Option<Arc<OutputType>>,
}

impl TurnInput {
    pub fn new(context: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            context: context.into(),
            text: text.into(),
            steerable: true,
            addressed: false,
            model_id: None,
            output: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TurnReply {
    pub text: String,
    pub silent: bool,
    pub delivered: bool,
    pub notice: Option<String>,
    pub usage: TurnUsage,
}

impl TurnReply {
    pub fn returned(text: impl Into<String>, usage: TurnUsage) -> Self {
        Self { text: text.into(), silent: false, delivered: false, notice: None, usage }
    }

    pub fn sent(messages: &[String], notice: Option<String>, usage: TurnUsage) -> Self {
        let texts = messages.iter().chain(&notice).map(String::as_str);
        let said: Vec<_> = texts.filter(|text| !text.is_empty()).collect();
        Self { text: said.join("\n\n"), silent: messages.is_empty(), delivered: true, notice, usage }
    }
}
