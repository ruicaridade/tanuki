use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use uuid::Uuid;

pub const PLUGIN_MANIFEST: &str = "plugin.json";
pub const PLUGIN_HOST_PORT: u16 = 7438;
pub const LARGEST_PLUGIN_MESSAGE: usize = 8 * 1024 * 1024;
pub const CONTEXT_META: &str = "tanuki/context";
pub const EVENTS_META: &str = "tanuki/events";
pub const FAILURE_META: &str = "tanuki/failure";

type JsonObject = Map<String, Value>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PluginBot {
    pub id: Uuid,
    pub name: String,
    pub display_name: String,
    #[serde(default)]
    pub avatar_url: Option<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginConnection {
    pub id: Uuid,
    pub name: String,
    #[serde(default)]
    pub credential: JsonObject,
    pub settings: JsonObject,
    pub bot_settings: JsonObject,
    #[serde(default)]
    pub bots: Vec<String>,
    #[serde(default)]
    pub others: Vec<OtherConnection>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OtherConnection {
    pub name: String,
    pub settings: JsonObject,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct PluginContext {
    pub bot: PluginBot,
    #[serde(default)]
    pub connection: Option<PluginConnection>,
    #[serde(default)]
    pub operation_id: Option<Uuid>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnOffer {
    #[serde(default)]
    pub instructions: Option<String>,
    #[serde(default)]
    pub tools: Option<Vec<String>>,
    #[serde(default)]
    pub servers: Vec<OfferedServer>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfferedServer {
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub read_prefixes: Vec<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct ConnectionCheck {
    pub credential: JsonObject,
    pub settings: JsonObject,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct TokenRequest {
    pub context: PluginContext,
    pub server: String,
    #[serde(default)]
    pub refused: Option<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TokenAnswer {
    #[serde(default)]
    pub token: Option<String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
pub struct DeliveryRequest {
    pub context: PluginContext,
    pub target: String,
    pub text: String,
    #[serde(default)]
    pub title: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeliveryAnswer {
    #[serde(default)]
    pub arguments: Option<JsonObject>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginEvent {
    #[serde(rename = "type")]
    pub event_type: String,
    #[serde(default)]
    pub key: Option<String>,
    #[serde(default)]
    pub data: JsonObject,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginFailure {
    pub message: String,
    #[serde(default)]
    pub permanent: bool,
    #[serde(default)]
    pub unwritten: bool,
}
