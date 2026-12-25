use std::sync::Arc;

use tanuki::prelude::*;
use tanuki::protocol::{ComputerIsolation, JobKind, JobStart, JobState};
use tanuki::services::{Command, CommandOutput, Commands, WorkspaceError};

use crate::access::Access;
use crate::fleet::{Fleet, finish};
use crate::host::{Machine, Purpose};
use crate::isolation::choose;
use crate::line::Line;

pub const CODE_SECONDS: u32 = 120;

pub struct CodeComputer {
    fleet: Arc<Fleet>,
    name: String,
    line: Line,
}

impl CodeComputer {
    pub async fn start(fleet: Arc<Fleet>) -> Result<Self> {
        let available = fleet.host.choices().await?;
        let choice = choose(&available, ComputerIsolation::Any).cloned();
        let unavailable = |reason| WorkspaceError::Unavailable { reason };
        let choice = choice.ok_or_else(|| unavailable("no isolation level is available".to_owned()))?;

        let machine = Machine {
            name: format!("code-{}", Uuid::new_v4().simple()),
            purpose: Purpose::Code,
            choice,
            offline: true,
            access: Access::new()?,
        };

        match fleet.start(&machine).await {
            Ok(started) => Ok(Self { fleet, name: machine.name, line: started.line }),
            Err(reason) => {
                fleet.host.stop(&machine.name).await?;
                Err(unavailable(reason).into())
            }
        }
    }
}

#[async_trait]
impl Commands for CodeComputer {
    async fn run(&self, command: Command) -> Result<CommandOutput> {
        let limit = command.timeout.map_or(u64::from(CODE_SECONDS), |timeout| timeout.as_secs());
        let start = JobStart {
            arguments: command.arguments,
            environment: command.environment.into_iter().collect(),
            kind: JobKind::Agent,
            limit_seconds: Some(limit.try_into().unwrap_or(CODE_SECONDS)),
            ..JobStart::default()
        };
        let job = Uuid::new_v4();
        self.line.start(job, &start).await?;

        let (state, output, status) = finish(&self.line, job).await?;
        let stdout = String::from_utf8_lossy(&output).into_owned();
        let stderr = status.errors;

        match state {
            JobState::Exited { code } => Ok(CommandOutput { exit_code: code, stdout, stderr }),
            JobState::TimedOut => {
                let message = format!("the code ran longer than {limit} seconds");
                Err(WorkspaceError::Timeout { message, stdout, stderr }.into())
            }
            ended => {
                Err(WorkspaceError::Failed { reason: format!("the code was stopped: {ended:?}") }.into())
            }
        }
    }

    async fn close(&self) -> Result {
        self.fleet.host.stop(&self.name).await
    }
}
