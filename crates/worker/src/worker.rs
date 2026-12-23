use std::sync::Arc;
use std::time::Duration;

use reqwest::{Client, StatusCode};
use secrecy::ExposeSecret;
use tanuki_protocol::{Assignment, HarnessResult, Progress, Registration, VERSION};
use tokio::time::{sleep, timeout};
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};
use uuid::Uuid;

use crate::channel::{Channel, ChannelError, exchange, http_client};
use crate::environments::Environment;
use crate::error::{Result, WorkerError};
use crate::settings::WorkerSettings;

const PAUSE: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, Default)]
pub struct Shutdown {
    pub draining: CancellationToken,
    pub stopping: CancellationToken,
}

pub struct RuntimeWorker {
    settings: WorkerSettings,
    environment: Arc<dyn Environment>,
    registration: Registration,
    client: Client,
}

impl RuntimeWorker {
    pub fn new(settings: WorkerSettings, environment: Arc<dyn Environment>) -> Result<Self> {
        environment.validate(&settings)?;
        hide_process();

        let registration = Registration {
            placement: settings.placement,
            version: VERSION,
            worker: Uuid::new_v4(),
            runtime: settings.runtime.clone(),
            harness: settings.harness,
            models: settings.models.clone(),
        };

        Ok(Self { settings, environment, registration, client: http_client()? })
    }

    pub async fn serve(&self, shutdown: &Shutdown) {
        while !shutdown.draining.is_cancelled() && !shutdown.stopping.is_cancelled() {
            if let Err(error) = self.once(&shutdown.stopping).await {
                warn!(%error, "the worker's attempt failed");
                shutdown.stopping.run_until_cancelled(sleep(PAUSE)).await;
            }
        }
    }

    pub async fn once(&self, stopping: &CancellationToken) -> Result<bool> {
        let claim = stopping.run_until_cancelled(self.claim()).await.transpose()?;
        let Some(assignment) = claim.flatten() else {
            return Ok(false);
        };
        self.accept(&assignment)?;

        let channel = Channel::new(self.client.clone(), &self.settings.endpoint(), assignment, 0);
        channel.send(Progress::Started).await?;

        match self.execute(&channel, stopping).await {
            Ok(result) => {
                channel.send(Progress::Completed(result)).await?;
                Ok(true)
            }
            Err(WorkerError::Channel(ChannelError::Refused(StatusCode::UNAUTHORIZED))) => {
                info!("Core took the turn back");
                Ok(true)
            }
            Err(error) => {
                channel.send(Progress::Interrupted).await.ok();
                Err(error)
            }
        }
    }

    async fn claim(&self) -> Result<Option<Assignment>, ChannelError> {
        let request = self
            .client
            .post(format!("{}/claim", self.settings.endpoint()))
            .bearer_auth(self.settings.token.expose_secret())
            .json(&self.registration);

        match exchange(request).await? {
            Some(reply) => Ok(Some(serde_json::from_slice(&reply)?)),
            None => Ok(None),
        }
    }

    fn accept(&self, assignment: &Assignment) -> Result<()> {
        if assignment.version != VERSION {
            return Err(WorkerError::Mismatch("protocol version"));
        }
        if assignment.runtime != self.registration.runtime {
            return Err(WorkerError::Mismatch("registered runtime"));
        }
        if !self.registration.models.contains(&assignment.model) {
            return Err(WorkerError::Mismatch("registered models"));
        }
        if assignment.placement != self.registration.placement {
            return Err(WorkerError::Mismatch("registered placement"));
        }

        Ok(())
    }

    async fn execute(&self, channel: &Channel, stopping: &CancellationToken) -> Result<HarnessResult> {
        let limit = time_limit(channel.assignment())?;
        let turn = timeout(limit, self.environment.execute(channel));

        stopping
            .run_until_cancelled(turn)
            .await
            .ok_or(WorkerError::Stopped)?
            .map_err(|_| WorkerError::TimedOut)?
    }
}

#[cfg(target_os = "linux")]
fn hide_process() {
    use rustix::process::{DumpableBehavior, set_dumpable_behavior};

    if let Err(error) = set_dumpable_behavior(DumpableBehavior::NotDumpable) {
        warn!(%error, "other processes of this account can read the worker's memory");
    }
}

#[cfg(not(target_os = "linux"))]
const fn hide_process() {}

pub fn time_limit(assignment: &Assignment) -> Result<Duration> {
    Duration::try_from_secs_f64(assignment.timeout)
        .ok()
        .filter(|limit| !limit.is_zero())
        .ok_or(WorkerError::Mismatch("turn's time limit"))
}
