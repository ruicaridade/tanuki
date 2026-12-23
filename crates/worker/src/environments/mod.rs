#[cfg(feature = "agentcore")]
pub mod agentcore;
pub mod local;

use async_trait::async_trait;
use tanuki_protocol::HarnessResult;

use crate::channel::Channel;
use crate::error::Result;
use crate::settings::{SettingsError, WorkerSettings};

#[async_trait]
pub trait Environment: Send + Sync {
    fn validate(&self, settings: &WorkerSettings) -> Result<(), SettingsError>;

    async fn execute(&self, channel: &Channel) -> Result<HarnessResult>;
}
