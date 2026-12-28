use garde::Validate;
use rust_decimal::Decimal;
use secrecy::SecretString;
use serde::Deserialize;
use serde_with::rust::double_option;
use url::Url;
use utoipa::ToSchema;

use crate::schema::connection::PluginName;
use crate::schema::control::positive;
use crate::schema::mcp::{McpDeployment, McpToolDeclaration, plain_https};
use crate::schema::schema;

#[schema]
pub enum SettingsSection {
    Limits,
    Plugins,
    McpServers,
}

#[schema]
pub enum Limit {
    BotsPerPerson,
    DefaultHourlyRequests,
    DefaultDailyUsd,
    DailyUsd,
}

#[schema]
pub struct LimitsDetail {
    pub bots_per_person: u32,
    pub default_hourly_requests: u32,
    pub default_daily_usd: Decimal,
    pub daily_usd: Option<Decimal>,
    pub locked: Vec<Limit>,
}

#[schema]
#[derive(Default)]
pub struct LimitsPatch {
    #[serde(default)]
    #[garde(inner(range(max = 100_000)))]
    pub bots_per_person: Option<u32>,
    #[serde(default)]
    #[garde(inner(range(min = 1, max = 1_000_000)))]
    pub default_hourly_requests: Option<u32>,
    #[serde(default)]
    #[garde(custom(positive))]
    pub default_daily_usd: Option<Decimal>,
    #[serde(
        default,
        deserialize_with = "double_option::deserialize",
        skip_serializing_if = "Option::is_none"
    )]
    #[garde(inner(custom(positive)))]
    pub daily_usd: Option<Option<Decimal>>,
}

#[schema]
pub struct PluginListItem {
    pub name: String,
    pub enabled: bool,
    pub locked: bool,
}

#[schema]
pub struct PluginUpdate {
    pub enabled: bool,
}

#[schema]
pub struct McpServerDetail {
    #[serde(flatten)]
    pub deployment: McpDeployment,
    pub locked: bool,
}

#[schema]
pub struct McpServerUpdate {
    #[garde(custom(plain_https))]
    #[schemars(with = "String")]
    #[schema(value_type = String)]
    pub url: Url,
    #[garde(length(min = 1, max = 500), dive)]
    pub tools: Vec<McpToolDeclaration>,
}

#[derive(Deserialize, ToSchema, Validate)]
#[serde(deny_unknown_fields)]
#[garde(allow_unvalidated)]
pub struct McpServerLookup {
    pub name: PluginName,
    #[garde(custom(plain_https))]
    #[schema(value_type = String)]
    pub url: Url,
    #[serde(default)]
    #[schema(value_type = Option<String>, write_only)]
    pub token: Option<SecretString>,
}

#[schema]
pub enum RestartState {
    Current,
    Needed,
    Restarting,
}

#[schema]
pub struct SettingsDetail {
    pub limits: LimitsDetail,
    pub plugins: Vec<PluginListItem>,
    pub mcp_servers: Vec<McpServerDetail>,
    pub restart: RestartState,
    pub problems: Vec<String>,
}
