use std::borrow::Cow;
use std::fmt;
use std::str::FromStr;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};
use utoipa::openapi::schema::{ObjectBuilder, Type};
use utoipa::openapi::{RefOr, Schema as OpenApiSchema};
use utoipa::{PartialSchema, ToSchema};

pub const OFFERED_MODELS: usize = 500;
const SHORT_TEXT: usize = 200;
const LONG_TEXT: usize = 1_000;
const LEVELS: usize = 20;
const LEVEL_LENGTH: usize = 32;
const LEVEL_PATTERN: &str = "^[a-z][a-z0-9_-]{0,31}$";

#[derive(Debug, thiserror::Error)]
#[error("a thinking level is up to {LEVEL_LENGTH} lowercase letters, digits, `_` and `-`")]
pub struct ThinkingLevelError;

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ThinkingLevel(String);

impl ThinkingLevel {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for ThinkingLevel {
    type Error = ThinkingLevelError;

    fn try_from(level: String) -> Result<Self, Self::Error> {
        let starts = level.starts_with(|first: char| first.is_ascii_lowercase());
        let known = |next: char| next.is_ascii_lowercase() || next.is_ascii_digit() || "_-".contains(next);

        if !starts || level.len() > LEVEL_LENGTH || !level.chars().all(known) {
            return Err(ThinkingLevelError);
        }

        Ok(Self(level))
    }
}

impl FromStr for ThinkingLevel {
    type Err = ThinkingLevelError;

    fn from_str(level: &str) -> Result<Self, Self::Err> {
        level.to_owned().try_into()
    }
}

impl From<ThinkingLevel> for String {
    fn from(level: ThinkingLevel) -> Self {
        level.0
    }
}

impl fmt::Display for ThinkingLevel {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl JsonSchema for ThinkingLevel {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        "ThinkingLevel".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({ "type": "string", "pattern": LEVEL_PATTERN })
    }
}

impl PartialSchema for ThinkingLevel {
    fn schema() -> RefOr<OpenApiSchema> {
        ObjectBuilder::new().schema_type(Type::String).pattern(Some(LEVEL_PATTERN)).into()
    }
}

impl ToSchema for ThinkingLevel {}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema, ToSchema)]
pub struct ModelChoice {
    pub model_id: String,
    pub name: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub thinking: Vec<ThinkingLevel>,
    #[serde(default)]
    pub default_thinking: Option<ThinkingLevel>,
}

impl ModelChoice {
    pub fn is_valid(&self) -> bool {
        let named = |text: &str| !text.trim().is_empty() && text.len() <= SHORT_TEXT;

        named(&self.model_id)
            && named(&self.name)
            && self.summary.len() <= LONG_TEXT
            && self.thinking.len() <= LEVELS
            && self.default_thinking.as_ref().is_none_or(|level| self.thinking.contains(level))
    }

    pub fn with_thinking<Level: AsRef<str>>(
        self,
        levels: impl IntoIterator<Item = Level>,
        default: Option<&str>,
    ) -> Self {
        let thinking: Vec<ThinkingLevel> =
            levels.into_iter().filter_map(|level| level.as_ref().parse().ok()).collect();
        let default_thinking =
            default.and_then(|default| thinking.iter().find(|level| level.as_str() == default).cloned());

        Self { thinking, default_thinking, ..self }
    }
}

impl<Id: Into<String>> From<Id> for ModelChoice {
    fn from(model_id: Id) -> Self {
        let model_id = model_id.into();

        Self {
            name: model_id.clone(),
            model_id,
            summary: String::new(),
            thinking: Vec::new(),
            default_thinking: None,
        }
    }
}
