use std::sync::Arc;
use std::time::Duration;

use futures::future::join_all;
use tanuki::prelude::*;
use tanuki::protocol::{AdapterOffer, ComputerHealth, MachineName, MachineStart, MachineState};
use tanuki::secrets::SecretSeal;
use tanuki::services::{ComputerReply, ComputerRequest, WorkspaceError};
use tokio::time::{Instant, sleep};

use crate::adapter::Adapter;
use crate::errors::ComputerError;
use crate::line::{Line, Lines};
use crate::models::Computer;
use crate::settings::ComputersSettings;

const START_PAUSE: Duration = Duration::from_millis(500);
const STOP_PAUSE: Duration = Duration::from_millis(250);
const OUTAGE_PAUSE: Duration = Duration::from_secs(1);
const OUTAGE_LIMIT: Duration = Duration::from_secs(12);
const STOP_LIMIT: Duration = Duration::from_secs(90);

pub struct Fleet {
    pub settings: ComputersSettings,
    pub adapter: Arc<Adapter>,
    pub seal: SecretSeal,
    lines: Lines,
}

pub struct Machine {
    pub name: MachineName,
    pub start: MachineStart,
}

pub enum Condition {
    Healthy(ComputerHealth),
    Silent,
    Unknown,
    Gone { reason: String },
}

impl Fleet {
    pub fn new(settings: ComputersSettings, adapter: Arc<Adapter>, seal: SecretSeal) -> Self {
        Self { settings, adapter, seal, lines: Lines::default() }
    }

    pub async fn line(&self, computer: &Computer) -> Result<Line> {
        let (Some(certificate), Some(token)) = (&computer.certificate, &computer.token) else {
            return Err(WorkspaceError::Asleep.into());
        };

        let name = Computer::name(computer.bot_id);
        self.lines.open(&self.adapter, name, certificate, self.seal.open(token)?).await
    }

    pub async fn send(&self, computer: &Computer, request: ComputerRequest) -> Result<ComputerReply> {
        let line = self.line(computer).await?;
        patiently(|| line.send(request.clone())).await
    }

    pub async fn offer(&self) -> Result<AdapterOffer> {
        patiently(|| self.adapter.offer()).await
    }

    pub async fn start(&self, machine: &Machine) -> std::result::Result<Line, String> {
        self.stop(&machine.name).await.map_err(|error| error.to_string())?;
        self.adapter.start(&machine.name, &machine.start).await.map_err(|error| error.to_string())?;

        let deadline = Instant::now() + self.settings.start();
        let mut problem = "it took too long to start".to_owned();

        while Instant::now() < deadline {
            match self.look(machine).await {
                Ok(Some(line)) => return Ok(line),
                Ok(None) => {}
                Err(Obstacle::Passing(reason)) => problem = reason,
                Err(Obstacle::Final(reason)) => return Err(reason),
            }
            sleep(START_PAUSE).await;
        }

        Err(problem)
    }

    async fn look(&self, machine: &Machine) -> std::result::Result<Option<Line>, Obstacle> {
        let state =
            self.adapter.state(&machine.name).await.map_err(|error| Obstacle::Passing(error.to_string()))?;
        match state {
            MachineState::Running => {}
            MachineState::Starting { reason: None } => return Ok(None),
            MachineState::Starting { reason: Some(reason) } => return Err(Obstacle::Passing(reason)),
            MachineState::Ended { reason } => return Err(Obstacle::Final(reason)),
            MachineState::Missing => {
                return Err(Obstacle::Final("it was removed while it started".to_owned()));
            }
        };

        let access = &machine.start.access;
        let line = Line::open(&self.adapter, machine.name.clone(), &access.certificate, access.token.clone())
            .map_err(|error| Obstacle::Final(error.to_string()))?;
        let Ok(health) = line.health(false).await else { return Ok(None) };

        if health.ready {
            return Ok(Some(line));
        }
        if health.reachable.is_empty() {
            return Ok(None);
        }

        let open = health.reachable.join(", ");
        Err(Obstacle::Passing(format!(
            "it could reach {open}, which has to be closed to computers. Whoever runs Tanuki can close it in the settings of what runs the computers"
        )))
    }

    pub async fn stop(&self, name: &MachineName) -> Result {
        self.adapter.stop(name).await?;
        let deadline = Instant::now() + STOP_LIMIT;

        while self.adapter.state(name).await? != MachineState::Missing {
            if Instant::now() > deadline {
                return Err(ComputerError::Computer("the old computer wouldn't stop".to_owned()).into());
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

        match self.adapter.state(&Computer::name(computer.bot_id)).await {
            Ok(MachineState::Missing) => Condition::Gone { reason: "it was removed".to_owned() },
            Ok(MachineState::Ended { reason }) => Condition::Gone { reason },
            Ok(MachineState::Starting { .. } | MachineState::Running) => Condition::Silent,
            Err(_) => Condition::Unknown,
        }
    }
}

async fn patiently<Answer, Attempt: Future<Output = Result<Answer>>>(
    attempt: impl Fn() -> Attempt,
) -> Result<Answer> {
    let deadline = Instant::now() + OUTAGE_LIMIT;

    loop {
        match attempt().await {
            Err(error)
                if matches!(error.find(), Some(ComputerError::AdapterUnreachable))
                    && Instant::now() < deadline =>
            {
                sleep(OUTAGE_PAUSE).await;
            }
            answer => return answer,
        }
    }
}

enum Obstacle {
    Passing(String),
    Final(String),
}
