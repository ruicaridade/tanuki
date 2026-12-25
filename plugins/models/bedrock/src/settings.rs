use std::time::Duration;

use aws_config::stalled_stream_protection::StalledStreamProtectionConfig;
use aws_config::timeout::TimeoutConfig;
use aws_config::{BehaviorVersion, SdkConfig};
use serde::Deserialize;

#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("{0}")]
    Unreadable(#[from] envy::Error),
    #[error("TANUKI_BEDROCK_READ_TIMEOUT must be a positive number of seconds")]
    ReadTimeout,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct BedrockSettings {
    #[serde(default = "fifteen_minutes")]
    read_timeout: u64,
}

const fn fifteen_minutes() -> u64 {
    900
}

impl BedrockSettings {
    pub fn from_environment() -> Result<Self, SettingsError> {
        let settings: Self = envy::prefixed("TANUKI_BEDROCK_").from_env()?;

        if settings.read_timeout == 0 {
            return Err(SettingsError::ReadTimeout);
        }
        Ok(settings)
    }

    pub const fn read_timeout(self) -> Duration {
        Duration::from_secs(self.read_timeout)
    }
}

pub async fn aws_configuration(read_timeout: Duration) -> SdkConfig {
    aws_config::defaults(BehaviorVersion::latest())
        .timeout_config(TimeoutConfig::builder().read_timeout(read_timeout).build())
        .stalled_stream_protection(StalledStreamProtectionConfig::disabled())
        .load()
        .await
}
