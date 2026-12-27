use std::time::Duration;

use futures::future::join_all;
use tanuki::plugin::PluginRegistry;
use tanuki::tracing::{info, warn};
use tokio::signal::unix::{SignalKind, signal};
use tokio::time::timeout;

use crate::restart::Restart;

const DRAIN_TIMEOUT: Duration = Duration::from_secs(8 * 60 + 30);
const SETTLE_TIMEOUT: Duration = Duration::from_secs(30);
const INTERRUPT_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy)]
pub enum Shutdown {
    Drained,
    Interrupted,
    Restarting,
}

impl Shutdown {
    pub async fn requested(plugins: &PluginRegistry, restart: &Restart) -> std::io::Result<Self> {
        let mut terminate = signal(SignalKind::terminate())?;
        let mut interrupt = signal(SignalKind::interrupt())?;

        tokio::select! {
            _ = interrupt.recv() => return Ok(Self::Interrupted),
            _ = terminate.recv() => info!("tanuki draining"),
            () = restart.requested() => {
                info!("tanuki draining before it restarts");

                tokio::select! {
                    _ = interrupt.recv() => return Ok(Self::Interrupted),
                    _ = terminate.recv() => info!("tanuki draining"),
                    () = drain(plugins) => return Ok(Self::Restarting),
                }
            }
        }

        tokio::select! {
            _ = terminate.recv() => Ok(Self::Interrupted),
            _ = interrupt.recv() => Ok(Self::Interrupted),
            () = drain(plugins) => Ok(Self::Drained),
        }
    }

    pub fn patience(self) -> Duration {
        match self {
            Self::Drained | Self::Restarting => SETTLE_TIMEOUT,
            Self::Interrupted => INTERRUPT_TIMEOUT,
        }
    }
}

async fn drain(plugins: &PluginRegistry) {
    let draining = join_all(plugins.runtimes().map(|runtime| async move {
        if let Err(error) = runtime.drain().await {
            warn!(runtime = runtime.name(), ?error, "couldn't drain a runtime");
        }
    }));

    if timeout(DRAIN_TIMEOUT, draining).await.is_err() {
        warn!("stopping with bot turns still running");
    }
}
