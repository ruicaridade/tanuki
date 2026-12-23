pub mod claude;
pub mod codex;
pub mod native;
#[cfg(feature = "bedrock")]
pub mod rig;

use async_trait::async_trait;
use tanuki_protocol::{HarnessKind, HarnessResult, Placement, WorkspaceKind};

use crate::channel::Channel;
use crate::error::{Result, WorkerError};

#[async_trait]
pub trait Harness: Send + Sync {
    fn kind(&self) -> HarnessKind;

    fn supports(&self, placement: Placement) -> bool {
        placement.workspace == WorkspaceKind::Local
    }

    async fn run(&self, channel: &Channel) -> Result<HarnessResult>;
}

pub trait PortableHarness: Harness {}

pub async fn run_monitored(harness: &dyn Harness, channel: &Channel) -> Result<HarnessResult> {
    if !harness.supports(channel.assignment().placement) {
        return Err(WorkerError::Mismatch("harness's workspace"));
    }

    tokio::select! {
        result = harness.run(channel) => result,
        error = channel.beat() => Err(error.into()),
        error = channel.narrate() => Err(error.into()),
    }
}
