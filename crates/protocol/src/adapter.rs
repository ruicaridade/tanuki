use std::fmt;
use std::ops::Deref;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::isolation::ComputerIsolation;

pub const ADAPTER_VERSION: &str = "v1";
pub const ADAPTER_PORT: u16 = 7437;
pub const SHORTEST_ADAPTER_TOKEN: usize = 32;
pub const LARGEST_ADAPTER_MESSAGE: usize = 64 * 1024;
pub const LARGEST_PASSED_MESSAGE: usize = 64 * 1024;

const LONGEST_MACHINE_NAME: usize = 63;

#[derive(Debug, Error)]
#[error("a machine's name has up to {LONGEST_MACHINE_NAME} lowercase letters, digits and dashes")]
pub struct InvalidMachineName;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct MachineName(String);

impl MachineName {
    pub fn unique(kind: &'static str, id: Uuid) -> Self {
        Self(format!("{kind}-{}", id.simple()))
    }
}

impl TryFrom<String> for MachineName {
    type Error = InvalidMachineName;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        let allowed = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-';
        let valid = (1..=LONGEST_MACHINE_NAME).contains(&name.len())
            && name.bytes().all(allowed)
            && !name.starts_with('-')
            && !name.ends_with('-');

        if valid { Ok(Self(name)) } else { Err(InvalidMachineName) }
    }
}

impl From<MachineName> for String {
    fn from(name: MachineName) -> Self {
        name.0
    }
}

impl Deref for MachineName {
    type Target = str;

    fn deref(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for MachineName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema, ToSchema,
)]
#[serde(rename_all = "snake_case")]
pub enum IsolationLevel {
    Container,
    Sandbox,
    Vm,
}

impl IsolationLevel {
    pub const fn satisfies(self, wanted: ComputerIsolation) -> bool {
        match wanted {
            ComputerIsolation::Any => true,
            ComputerIsolation::Sandbox => !matches!(self, Self::Container),
            ComputerIsolation::Vm => matches!(self, Self::Vm),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IsolationOffer {
    pub level: IsolationLevel,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfferRead {
    pub browser: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdapterOffer {
    pub isolation: Vec<IsolationOffer>,
    pub revision: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MachinePurpose {
    Bot,
    Code,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MachineNetwork {
    Public,
    Offline,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MachineAccess {
    pub token: String,
    pub certificate: String,
    pub key: String,
}

impl fmt::Debug for MachineAccess {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("MachineAccess")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MachineBrowser {
    pub idle_seconds: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MachineStart {
    pub purpose: MachinePurpose,
    pub isolation: IsolationLevel,
    pub network: MachineNetwork,
    pub browser: Option<MachineBrowser>,
    pub access: MachineAccess,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields, tag = "state")]
pub enum MachineState {
    Missing,
    Starting { reason: Option<String> },
    Running,
    Ended { reason: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdapterProblem {
    Unauthorized,
    WrongVersion,
    Invalid,
    NotRunning,
    NotOffered,
    TooMany,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AdapterRefusal {
    pub problem: AdapterProblem,
    pub reason: String,
}
