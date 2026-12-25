use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema, ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum ComputerIsolation {
    #[default]
    Any,
    Sandbox,
    Vm,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum NetworkIsolation {
    #[default]
    Any,
    Offline,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema, ToSchema)]
#[serde(deny_unknown_fields, default)]
pub struct IsolationPolicy {
    pub computer: ComputerIsolation,
    pub network: NetworkIsolation,
    #[schemars(range(min = 1))]
    pub timeout_seconds: Option<u32>,
}

impl IsolationPolicy {
    pub fn and(self, other: Self) -> Self {
        let offline = [self.network, other.network].contains(&NetworkIsolation::Offline);

        Self {
            computer: self.computer.max(other.computer),
            network: if offline { NetworkIsolation::Offline } else { NetworkIsolation::Any },
            timeout_seconds: self.timeout_seconds.into_iter().chain(other.timeout_seconds).min(),
        }
    }
}
