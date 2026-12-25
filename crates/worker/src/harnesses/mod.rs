pub mod claude;
pub mod codex;
pub mod native;
#[cfg(feature = "bedrock")]
pub mod rig;

use async_trait::async_trait;
use tanuki_protocol::{HarnessKind, HarnessResult};

use crate::channel::Channel;
use crate::error::Result;

#[async_trait]
pub trait Harness: Send + Sync {
    fn kind(&self) -> HarnessKind;

    async fn run(&self, channel: &Channel) -> Result<HarnessResult>;
}

pub async fn run_monitored(harness: &dyn Harness, channel: &Channel) -> Result<HarnessResult> {
    tokio::select! {
        result = harness.run(channel) => result,
        error = channel.beat() => Err(error.into()),
        error = channel.narrate() => Err(error.into()),
    }
}
