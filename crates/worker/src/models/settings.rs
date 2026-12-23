use std::time::Duration;

use aws_config::stalled_stream_protection::StalledStreamProtectionConfig;
use aws_config::timeout::TimeoutConfig;
use aws_config::{BehaviorVersion, SdkConfig};
use figment::Figment;
use figment::providers::Env;
use serde::Deserialize;

use crate::settings::SettingsError;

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
        let settings: Self = Figment::from(Env::prefixed("TANUKI_BEDROCK_"))
            .extract()
            .map_err(Box::new)?;

        if settings.read_timeout == 0 {
            return Err(SettingsError::Seconds("TANUKI_BEDROCK_READ_TIMEOUT"));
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
