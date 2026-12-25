use std::sync::Arc;
use std::time::Duration;

use tanuki::prelude::*;
use tanuki::protocol::{ComputerIsolation, JobKind, JobStart, JobState, JobStatus};
use tanuki::services::{Command, CommandOutput, Commands, WorkspaceError};
use tanuki::tracing::warn;
use tokio::time::timeout;

use crate::access::Access;
use crate::fleet::Fleet;
use crate::host::{Machine, Purpose};
use crate::isolation::choose;
use crate::line::Line;

pub const CODE_SECONDS: u32 = 120;
const LARGEST_OUTPUT: usize = 1 << 20;
const GRACE: Duration = Duration::from_secs(30);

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

    async fn finish(&self, job: Uuid) -> Result<(JobStatus, Vec<u8>)> {
        let mut output = Vec::new();

        loop {
            let (status, read) = self.line.read(job, output.len() as u64, true).await?;
            if output.len() + read.len() > LARGEST_OUTPUT {
                let reason = format!("the code printed more than {LARGEST_OUTPUT} bytes, so it was stopped");
                return Err(WorkspaceError::Failed { reason }.into());
            }
            output.extend_from_slice(&read);

            if !status.is_running() && output.len() as u64 >= status.size {
                return Ok((status, output));
            }
        }
    }
}

#[async_trait]
impl Commands for CodeComputer {
    async fn run(&self, command: Command) -> Result<CommandOutput> {
        let limit = command.timeout.unwrap_or(Duration::from_secs(CODE_SECONDS.into()));
        let overdue = format!("the code ran longer than {} seconds", limit.as_secs());
        let start = JobStart {
            arguments: command.arguments,
            environment: command.environment.into_iter().collect(),
            kind: JobKind::Piped,
            limit_seconds: Some(limit.as_secs().try_into().unwrap_or(CODE_SECONDS)),
            ..JobStart::default()
        };
        let job = Uuid::new_v4();
        self.line.start(job, &start).await?;

        let finished = timeout(limit + GRACE, self.finish(job)).await.unwrap_or_else(|_| {
            let (stdout, stderr) = Default::default();
            Err(WorkspaceError::Timeout { message: overdue.clone(), stdout, stderr }.into())
        });
        if finished.is_err()
            && let Err(error) = self.line.stop(job).await
        {
            warn!(%error, "the code couldn't be stopped");
        }

        let (status, output) = finished?;
        let stdout = String::from_utf8_lossy(&output).into_owned();
        let stderr = status.errors;

        match status.state {
            JobState::Exited { code } => Ok(CommandOutput { exit_code: code, stdout, stderr }),
            JobState::TimedOut => Err(WorkspaceError::Timeout { message: overdue, stdout, stderr }.into()),
            ended => {
                Err(WorkspaceError::Failed { reason: format!("the code was stopped: {ended:?}") }.into())
            }
        }
    }

    async fn close(&self) -> Result {
        self.fleet.host.stop(&self.name).await
    }
}
