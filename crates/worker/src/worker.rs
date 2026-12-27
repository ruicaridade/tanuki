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
use crate::error::{Result, WorkerError};
use crate::harness::{Harness, run_monitored};
use crate::settings::WorkerSettings;

const PAUSE: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, Default)]
pub struct Shutdown {
    pub draining: CancellationToken,
    pub stopping: CancellationToken,
}

#[derive(Clone)]
pub struct RuntimeWorker {
    settings: WorkerSettings,
    harness: Arc<dyn Harness>,
    registration: Registration,
    client: Client,
}

impl RuntimeWorker {
    pub async fn new(settings: WorkerSettings, harness: Arc<dyn Harness>) -> Result<Self> {
        let unlisted = settings.models.is_empty() && harness.takes_unlisted();
        let models = settings.offer(harness.models().await?, unlisted)?;
        let registration = Registration {
            version: VERSION,
            worker: Uuid::new_v4(),
            runtime: settings.runtime.clone(),
            models,
            unlisted,
            account: harness.account(),
        };

        Ok(Self { settings, harness, registration, client: http_client()? })
    }

    pub fn identifier(&self) -> Uuid {
        self.registration.worker
    }

    pub fn twin(&self) -> Self {
        let registration = Registration { worker: Uuid::new_v4(), ..self.registration.clone() };
        Self { registration, ..self.clone() }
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
        if !self.registration.offers(&assignment.model) {
            return Err(WorkerError::Mismatch("registered models"));
        }

        Ok(())
    }

    async fn execute(&self, channel: &Channel, stopping: &CancellationToken) -> Result<HarnessResult> {
        let limit = time_limit(channel.assignment())?;
        let turn = timeout(limit, run_monitored(self.harness.as_ref(), channel));

        stopping
            .run_until_cancelled(turn)
            .await
            .ok_or(WorkerError::Stopped)?
            .map_err(|_| WorkerError::TimedOut)?
    }
}

pub fn time_limit(assignment: &Assignment) -> Result<Duration> {
    Duration::try_from_secs_f64(assignment.timeout)
        .ok()
        .filter(|limit| !limit.is_zero())
        .ok_or(WorkerError::Mismatch("turn's time limit"))
}
