mod host;
mod runtime;

pub use host::AgentCoreHost;
pub use runtime::AgentCoreRuntime;

use serde::{Deserialize, Serialize};
use tanuki_protocol::{Assignment, HarnessResult};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AgentCoreError {
    #[error("the AgentCore Runtime couldn't be invoked: {0}")]
    Invoke(String),
    #[error("the AgentCore Runtime's answer was cut off: {0}")]
    CutOff(String),
    #[error("the AgentCore Runtime's answer can't be read: {0}")]
    Unreadable(#[from] serde_json::Error),
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Invocation {
    pub assignment: Assignment,
    pub sequence: u64,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Outcome {
    pub result: HarnessResult,
    pub sequence: u64,
}
