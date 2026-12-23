use std::time::Duration;

use garde::Validate;
use serde::Deserialize;

#[derive(Deserialize, Validate)]
#[serde(default)]
#[garde(allow_unvalidated)]
pub struct BrowserSettings {
    pub identifier: String,
    pub timeout: i32,
    #[garde(range(min = 0.001))]
    pub action_timeout: f64,
    #[garde(range(min = 0.001))]
    pub navigation_timeout: f64,
    #[garde(range(min = 1))]
    pub snapshot_limit: usize,
}

impl BrowserSettings {
    pub fn action_timeout(&self) -> Duration {
        Duration::from_secs_f64(self.action_timeout)
    }

    pub fn navigation_timeout(&self) -> Duration {
        Duration::from_secs_f64(self.navigation_timeout)
    }
}

impl Default for BrowserSettings {
    fn default() -> Self {
        Self {
            identifier: "aws.browser.v1".to_owned(),
            timeout: 3600,
            action_timeout: 15.0,
            navigation_timeout: 30.0,
            snapshot_limit: 40_000,
        }
    }
}
