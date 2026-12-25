use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum Isolation {
    #[default]
    Any,
    Isolated,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum NetworkIsolation {
    #[default]
    Any,
    Offline,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum FilesystemIsolation {
    #[default]
    Any,
    Ephemeral,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(deny_unknown_fields, default)]
pub struct IsolationPolicy {
    pub harness: Isolation,
    pub workspace: Isolation,
    pub network: NetworkIsolation,
    pub filesystem: FilesystemIsolation,
    #[schemars(range(min = 1))]
    pub timeout_seconds: Option<u32>,
}

impl IsolationPolicy {
    pub fn asks_for_nothing(&self) -> bool {
        self.harness == Isolation::Any
            && self.workspace == Isolation::Any
            && self.network == NetworkIsolation::Any
            && self.filesystem == FilesystemIsolation::Any
    }
}
