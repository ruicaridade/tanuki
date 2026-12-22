use std::sync::Arc;

use regex::Regex;
use serde_json::Value;
use std::sync::LazyLock;

use crate::error::Result;
use crate::protocol::TurnUsage;
use crate::schema::{json_schema, parse};

pub const SILENT_REPLY: &str = "NO_REPLY";
const SILENT_MARKERS: [&str; 4] = ["[SILENT]", "SILENT", "NO_REPLY", "NO REPLY"];
const MARKER_LENGTH_CAP: usize = 64;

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
        Self {
            schema: json_schema::<T>,
            check: |value| parse::<T>(value).map(drop),
        }
    }
}

#[derive(Clone)]
pub struct TurnInput {
    pub context: String,
    pub text: String,
    pub steerable: bool,
    pub model_id: Option<String>,
    pub output: Option<Arc<OutputType>>,
}

impl TurnInput {
    pub fn new(context: impl Into<String>, text: impl Into<String>) -> Self {
        Self {
            context: context.into(),
            text: text.into(),
            steerable: true,
            model_id: None,
            output: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TurnReply {
    pub text: String,
    pub silent: bool,
    pub usage: TurnUsage,
}

impl TurnReply {
    pub fn parse(text: &str, usage: TurnUsage) -> Self {
        if is_silent_reply(text) {
            return Self {
                text: String::new(),
                silent: true,
                usage,
            };
        }

        let text = match text.trim_end().rsplit_once('\n') {
            Some((head, tail)) if !head.trim().is_empty() && is_silent_reply(tail) => head.trim_end(),
            _ => text,
        };

        Self {
            text: text.to_owned(),
            silent: false,
            usage,
        }
    }
}

pub fn is_silent_reply(text: &str) -> bool {
    let stripped = text.trim();

    if stripped.is_empty() || stripped.chars().count() > MARKER_LENGTH_CAP {
        return false;
    }

    [stripped, trim_punctuation(stripped)]
        .into_iter()
        .any(|candidate| SILENT_MARKERS.contains(&canonical(candidate).as_str()))
}

fn canonical(text: &str) -> String {
    static INVISIBLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\p{Cf}").expect("a valid pattern"));

    let visible = INVISIBLE.replace_all(text, "").to_uppercase();
    let collapsed = visible.split_whitespace().collect::<Vec<_>>().join(" ");
    collapsed.replace("[ ", "[").replace(" ]", "]")
}

fn trim_punctuation(text: &str) -> &str {
    static EDGES: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[\p{P}--\[\]]*(.*?)[\p{P}--\[\]]*$").expect("a valid pattern"));

    EDGES
        .captures(text)
        .and_then(|found| found.get(1))
        .map_or(text, |found| found.as_str().trim())
}
