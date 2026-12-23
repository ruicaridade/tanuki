use std::time::Duration;

use garde::Validate;
use serde::Deserialize;

#[derive(Deserialize, Validate)]
#[serde(default)]
#[garde(allow_unvalidated)]
pub struct CodeInterpreterSettings {
    pub identifier: String,
    pub workflow_code: bool,
    #[garde(pattern(r"^[a-zA-Z][a-zA-Z0-9_]{0,47}$"))]
    pub public_name: String,
    #[garde(range(min = 1))]
    pub timeout: i32,
    #[garde(range(min = 0.001))]
    ready_timeout: f64,
    #[garde(range(min = 0.001))]
    ready_poll_interval: f64,
}

impl CodeInterpreterSettings {
    pub fn ready_timeout(&self) -> Duration {
        Duration::from_secs_f64(self.ready_timeout)
    }

    pub fn ready_poll_interval(&self) -> Duration {
        Duration::from_secs_f64(self.ready_poll_interval)
    }
}

impl Default for CodeInterpreterSettings {
    fn default() -> Self {
        Self {
            identifier: "aws.codeinterpreter.v1".to_owned(),
            workflow_code: false,
            public_name: "tanuki_public".to_owned(),
            timeout: 3600,
            ready_timeout: 300.0,
            ready_poll_interval: 5.0,
        }
    }
}
