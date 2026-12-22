use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::schema::bot::BotName;
use crate::schema::{JsonObject, schema};
use crate::text;

text!(pub ConnectionName(1..=50) matching r"^[a-z][a-z0-9-]{0,49}$");
text!(pub PluginName(1..=50) matching r"^[a-z][a-z0-9_]{0,49}$");

const CONNECTION: &str = "Short handle for the connection, such as 'readonly' or 'admin'";
const PLUGIN: &str = "The integration's plugin name, as list_connection_types names it";
const BOT_SETTINGS: &str =
    "Settings for this bot, matching the plugin's bot_settings_schema; omit for defaults";

#[schema]
pub struct ConnectionCreate {
    #[schemars(description = PLUGIN)]
    pub plugin: PluginName,
    #[schemars(description = CONNECTION)]
    pub name: ConnectionName,
    #[schema(value_type = Object)]
    pub credential: JsonObject,
    #[serde(default)]
    #[schema(value_type = Object)]
    pub settings: JsonObject,
}

#[schema]
pub struct ConnectionPatch {
    #[serde(default)]
    #[schema(value_type = Option<Object>)]
    pub credential: Option<JsonObject>,
    #[serde(default)]
    #[schema(value_type = Option<Object>)]
    pub settings: Option<JsonObject>,
}

#[schema]
pub struct ConnectionDetail {
    pub plugin: String,
    pub name: String,
    #[schema(value_type = Object)]
    pub settings: JsonObject,
    pub bots: Vec<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[schema]
pub struct ConnectionListItem {
    pub plugin: String,
    pub name: String,
    pub bots: Vec<String>,
}

#[schema]
pub struct ConnectionTypeListItem {
    #[serde(default)]
    pub checkable: bool,
    pub plugin: String,
    pub description: String,
    #[schema(value_type = Object)]
    pub credential_schema: serde_json::Value,
    #[schema(value_type = Object)]
    pub settings_schema: serde_json::Value,
    #[schema(value_type = Object)]
    pub bot_settings_schema: serde_json::Value,
}

#[schema]
pub struct BotConnectionUpdate {
    pub connection: ConnectionName,
    #[serde(default)]
    #[schema(value_type = Object)]
    pub settings: JsonObject,
}

#[schema]
pub struct BotConnectionDetail {
    pub plugin: String,
    pub connection: String,
    #[schema(value_type = Object)]
    pub settings: JsonObject,
}

#[schema]
#[derive(Eq)]
pub struct BotConnectionVersion {
    pub bot_id: Uuid,
    pub connection_id: Uuid,
    pub id: Uuid,
    pub updated_at: DateTime<Utc>,
    pub connection_updated_at: DateTime<Utc>,
}

#[derive(Clone)]
pub struct UnsealedConnection {
    pub binding: BotConnectionVersion,
    pub id: Uuid,
    pub name: String,
    pub credential: JsonObject,
    pub settings: JsonObject,
    pub bot_settings: JsonObject,
}

#[schema]
pub struct ConnectionBuilderBot {
    #[schemars(description = "Handle of the bot")]
    pub bot: BotName,
}

#[schema]
pub struct ConnectionBuilderAssign {
    #[schemars(description = "Handle of the bot to connect")]
    pub bot: BotName,
    #[schemars(description = PLUGIN)]
    pub plugin: PluginName,
    #[schemars(description = "Name of the connection, from list_connections")]
    pub connection: ConnectionName,
    #[serde(default)]
    #[schemars(description = BOT_SETTINGS)]
    #[schema(value_type = Object)]
    pub settings: JsonObject,
}

#[schema]
pub struct ConnectionBuilderUnassign {
    #[schemars(description = "Handle of the bot to disconnect")]
    pub bot: BotName,
    #[schemars(description = PLUGIN)]
    pub plugin: PluginName,
}
