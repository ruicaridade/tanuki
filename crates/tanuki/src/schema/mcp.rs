use std::collections::{BTreeMap, BTreeSet};

use garde::Validate;
use schemars::JsonSchema;
use secrecy::{ExposeSecret, SecretString};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use url::Url;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::protocol::CALL_ID_META;
use crate::schema::access::BotAccessLevel;
use crate::schema::connection::PluginName;
use crate::schema::permission::{ArgumentRule, Decision, EnforcedValue, ToolName, usable};
use crate::schema::{JsonObject, schema};
use crate::text;

text!(pub CallId(1..=200) matching r"^[A-Za-z0-9_.:|=-]{1,200}$");

const SHORTEST_TOKEN: usize = 32;

#[derive(Clone, Debug, Deserialize, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct McpGrant {
    #[garde(custom(long_enough))]
    pub token: SecretString,
    pub user_id: Uuid,
    pub bot: String,
    pub tools: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(untagged)]
pub enum RequestId {
    Text(String),
    Number(i64),
}

impl std::fmt::Display for RequestId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text(id) => id.fmt(formatter),
            Self::Number(id) => id.fmt(formatter),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, ToSchema)]
pub enum JsonRpc {
    #[default]
    #[serde(rename = "2.0")]
    V2,
}

#[derive(Clone, Debug, PartialEq, Deserialize, ToSchema, Validate)]
#[garde(allow_unvalidated)]
pub struct McpRequest {
    pub jsonrpc: JsonRpc,
    pub method: String,
    #[serde(default)]
    pub id: Option<RequestId>,
    #[serde(default)]
    #[schema(value_type = Object)]
    pub params: JsonObject,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
pub struct McpCall {
    pub name: String,
    #[serde(default)]
    pub arguments: JsonObject,
    #[serde(default, rename = "_meta")]
    pub meta: JsonObject,
}

impl McpCall {
    pub fn call_id(&self) -> Option<&str> {
        self.meta.get(CALL_ID_META).and_then(Value::as_str).filter(|id| !id.is_empty())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct McpDefinition {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum McpContent {
    Text {
        text: String,
    },
    Image {
        data: String,
        #[serde(rename = "mimeType")]
        mime_type: String,
    },
    #[serde(untagged)]
    Other(JsonObject),
}

impl McpContent {
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text { text: text.into() }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct McpResult {
    pub content: Vec<McpContent>,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub structured_content: Value,
    #[serde(default)]
    pub is_error: bool,
}

impl McpResult {
    pub fn text(text: impl Into<String>) -> Self {
        Self { content: vec![McpContent::text(text)], ..Self::default() }
    }

    pub fn failure(message: impl Into<String>) -> Self {
        Self { is_error: true, ..Self::text(message) }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema, ToSchema)]
pub struct McpError {
    pub code: i32,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema, ToSchema)]
pub struct McpResponse {
    pub jsonrpc: JsonRpc,
    pub id: Option<RequestId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<McpError>,
}

impl McpResponse {
    pub fn success(id: Option<RequestId>, result: impl Serialize) -> serde_json::Result<Self> {
        Ok(Self { jsonrpc: JsonRpc::V2, id, result: Some(serde_json::to_value(result)?), error: None })
    }

    pub fn failure(id: Option<RequestId>, code: i32, message: &str) -> Self {
        let error = McpError { code, message: message.to_owned() };
        Self { jsonrpc: JsonRpc::V2, id, result: None, error: Some(error) }
    }
}

#[schema]
pub struct McpToolDeclaration {
    pub name: ToolName,
    #[garde(length(min = 1))]
    pub description: String,
    #[serde(default = "usable")]
    pub level: BotAccessLevel,
    #[serde(default)]
    pub default: Decision,
    #[serde(default)]
    #[garde(dive)]
    pub constraints: Vec<ArgumentRule>,
    #[serde(default)]
    pub enforced: BTreeMap<String, EnforcedValue>,
    #[serde(default)]
    pub arguments: Option<BTreeSet<String>>,
}

#[schema]
pub struct McpDeployment {
    pub name: PluginName,
    #[garde(custom(plain_https))]
    #[schemars(with = "String")]
    #[schema(value_type = String)]
    pub url: Url,
    #[garde(length(min = 1), dive)]
    pub tools: Vec<McpToolDeclaration>,
}

fn long_enough(token: &SecretString, (): &()) -> garde::Result {
    if token.expose_secret().chars().count() >= SHORTEST_TOKEN {
        Ok(())
    } else {
        Err(garde::Error::new(format!("the token needs at least {SHORTEST_TOKEN} characters")))
    }
}

fn plain_https(url: &Url, (): &()) -> garde::Result {
    let plain = url.scheme() == "https"
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && url.query().is_none();

    if plain {
        Ok(())
    } else {
        Err(garde::Error::new("MCP endpoints must be HTTPS URLs without credentials, query or fragment"))
    }
}
