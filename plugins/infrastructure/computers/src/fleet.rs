use std::sync::Arc;
use std::time::Duration;

use futures::future::join_all;
use tanuki::prelude::*;
use tanuki::protocol::{ComputerHealth, JobKind, JobStart, JobState, JobStatus};
use tanuki::secrets::SecretSeal;
use tanuki::services::WorkspaceError;
use tanuki::tracing::warn;
use tokio::time::{Instant, sleep};

use crate::errors::ComputerError;
use crate::host::{Host, Machine, MachineState};
use crate::line::{Line, Lines};
use crate::models::Computer;
use crate::settings::ComputersSettings;

const START_PAUSE: Duration = Duration::from_millis(500);
const STOP_PAUSE: Duration = Duration::from_millis(250);
const STOP_LIMIT: Duration = Duration::from_secs(90);
const UPDATE_PROGRAM: &str = "tanuki-update";
const UPDATE_SECONDS: u32 = 900;

pub struct Fleet {
    pub settings: ComputersSettings,
    pub host: Arc<dyn Host>,
    pub seal: SecretSeal,
    lines: Lines,
}

pub struct Started {
    pub address: String,
    pub line: Line,
}

pub enum Condition {
    Healthy(ComputerHealth),
    Silent,
    Gone { reason: String },
}

impl Fleet {
    pub fn new(settings: ComputersSettings, host: Arc<dyn Host>, seal: SecretSeal) -> Self {
        Self { settings, host, seal, lines: Lines::default() }
    }

    pub async fn line(&self, computer: &Computer) -> Result<Line> {
        let (Some(address), Some(certificate), Some(token)) =
            (&computer.address, &computer.certificate, &computer.token)
        else {
            return Err(WorkspaceError::Asleep.into());
        };

        self.lines.open(address, certificate, self.seal.open(token)?).await
    }

    pub async fn start(&self, machine: &Machine) -> std::result::Result<Started, String> {
        self.stop(&machine.name).await.map_err(|error| error.to_string())?;
        self.host.start(machine).await.map_err(|error| error.to_string())?;

        let deadline = Instant::now() + self.settings.start();
        let mut problem = "it took too long to start".to_owned();

        while Instant::now() < deadline {
            match self.look(machine).await {
                Ok(Some(started)) => return Ok(started),
                Ok(None) => {}
                Err(Obstacle::Passing(reason)) => problem = reason,
                Err(Obstacle::Final(reason)) => return Err(reason),
            }
            sleep(START_PAUSE).await;
        }

        Err(problem)
    }

    async fn look(&self, machine: &Machine) -> std::result::Result<Option<Started>, Obstacle> {
        let state =
            self.host.state(&machine.name).await.map_err(|error| Obstacle::Passing(error.to_string()))?;
        let address = match state {
            MachineState::Running { address } => address,
            MachineState::Starting { reason: None } => return Ok(None),
            MachineState::Starting { reason: Some(reason) } => return Err(Obstacle::Passing(reason)),
            MachineState::Ended { reason } => return Err(Obstacle::Final(reason)),
            MachineState::Missing => {
                return Err(Obstacle::Final("it was removed while it started".to_owned()));
            }
        };

        let access = &machine.access;
        let line = Line::open(&address, &access.certificate, access.token.clone())
            .map_err(|error| Obstacle::Final(error.to_string()))?;
        let Ok(health) = line.health(false).await else { return Ok(None) };

        if health.ready {
            return Ok(Some(Started { address, line }));
        }
        if health.reachable.is_empty() {
            return Ok(None);
        }

        let open = health.reachable.join(", ");
        Err(Obstacle::Passing(format!(
            "it could reach {open}, so the cluster's network policies don't protect it"
        )))
    }

    pub async fn stop(&self, name: &str) -> Result {
        self.host.stop(name).await?;
        let deadline = Instant::now() + STOP_LIMIT;

        while self.host.state(name).await? != MachineState::Missing {
            if Instant::now() > deadline {
                return Err(ComputerError::Host("the old computer wouldn't stop".to_owned()).into());
            }
            sleep(STOP_PAUSE).await;
        }

        Ok(())
    }

    pub async fn examine(&self, computers: Vec<Computer>) -> Vec<(Computer, Condition)> {
        join_all(computers.into_iter().map(async |computer| {
            let condition = self.condition(&computer).await;
            (computer, condition)
        }))
        .await
    }

    pub async fn condition(&self, computer: &Computer) -> Condition {
        if let Ok(line) = self.line(computer).await
            && let Ok(health) = line.health(true).await
        {
            return Condition::Healthy(health);
        }

        match self.host.state(&Computer::name(computer.bot_id)).await {
            Ok(MachineState::Missing) => Condition::Gone { reason: "it was removed".to_owned() },
            Ok(MachineState::Ended { reason }) => Condition::Gone { reason },
            Ok(MachineState::Starting { .. } | MachineState::Running { .. }) | Err(_) => Condition::Silent,
        }
    }

    pub async fn update_agents(&self, computer: &Computer) {
        let start = JobStart {
            arguments: vec![UPDATE_PROGRAM.to_owned()],
            kind: JobKind::Upkeep,
            limit_seconds: Some(UPDATE_SECONDS),
            ..JobStart::default()
        };
        let started = async { self.line(computer).await?.start(Uuid::new_v4(), &start).await };

        if let Err(error) = started.await {
            warn!(bot = %computer.bot_id, %error, "the computer's agents weren't updated");
        }
    }
}

enum Obstacle {
    Passing(String),
    Final(String),
}

pub async fn finish(line: &Line, job: Uuid) -> Result<(JobState, Vec<u8>, JobStatus)> {
    let mut output = Vec::new();

    loop {
        let (status, read) = line.read(job, output.len() as u64, true).await?;
        output.extend_from_slice(&read);

        if !status.is_running() && output.len() as u64 >= status.size {
            return Ok((status.state.clone(), output, status));
        }
    }
}
