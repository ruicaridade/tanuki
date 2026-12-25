use std::sync::Arc;
use std::time::Duration;

use rig_core::tool::{Tool, ToolContext, ToolExecutionError, args_schema};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;
use tanuki_protocol::{JobKind, JobRead, JobStart, JobState, JobStatus, LONGEST_WAIT_SECONDS};
use tokio::time::sleep;
use uuid::Uuid;

use super::files::explain;
use crate::computer::{Computer, ComputerError};

const USUAL_SECONDS: u32 = 120;
const MOST_SECONDS: u32 = 3600;
const HEAD: usize = 10_000;
const TAIL: usize = 20_000;
const BETWEEN_READS: Duration = Duration::from_millis(500);

pub struct Shell(pub Arc<Computer>);

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ShellCommand {
    #[schemars(description = "The command line, run with `bash -c`.")]
    command: String,
    #[schemars(
        description = "Seconds before the command is stopped, 120 by default",
        range(min = 1, max = 3600)
    )]
    timeout_seconds: Option<u32>,
    #[schemars(description = "The folder to run it in, relative to your home folder")]
    cwd: Option<String>,
    #[schemars(description = "Start it, return at once and leave it running after this turn")]
    #[serde(default)]
    background: bool,
}

impl Shell {
    async fn run(&self, wanted: ShellCommand) -> Result<String, ComputerError> {
        self.0.place_skills().await?;

        let seconds = wanted.timeout_seconds.unwrap_or(USUAL_SECONDS).clamp(1, MOST_SECONDS);
        let job = Uuid::new_v4();
        let start = JobStart {
            arguments: vec!["bash".to_owned(), "-c".to_owned(), wanted.command],
            folder: wanted.cwd,
            turn: Some(self.0.turn()),
            kind: if wanted.background { JobKind::Background } else { JobKind::Command },
            limit_seconds: (!wanted.background).then_some(seconds),
            ..JobStart::default()
        };

        let status = self.0.start(job, &start).await?;
        if wanted.background {
            return Ok(describe_background(&status));
        }

        let status = self.wait(job, status).await?;
        let output = self.collect(job, &status).await?;
        Ok(format!("{output}[{}]", describe_end(&status.state, seconds)))
    }

    async fn wait(&self, job: Uuid, mut status: JobStatus) -> Result<JobStatus, ComputerError> {
        while status.is_running() {
            let wanted = JobRead {
                from: status.size,
                limit: Some(0),
                wait: LONGEST_WAIT_SECONDS,
                ..JobRead::default()
            };
            status = self.0.read(job, &wanted).await?.0;

            if status.is_running() {
                sleep(BETWEEN_READS).await;
            }
        }

        Ok(status)
    }

    async fn collect(&self, job: Uuid, status: &JobStatus) -> Result<String, ComputerError> {
        let kept = (HEAD + TAIL) as u64;
        let read = async |from: u64, limit: usize| {
            let wanted = JobRead { from, limit: Some(limit), ..JobRead::default() };
            let (_, content) = self.0.read(job, &wanted).await?;
            Ok::<_, ComputerError>(String::from_utf8_lossy(&content).into_owned())
        };

        if status.size <= kept {
            return Ok(end_line(read(0, HEAD + TAIL).await?));
        }

        let head = end_line(read(0, HEAD).await?);
        let tail = end_line(read(status.size - TAIL as u64, TAIL).await?);
        let (cut, log) = (status.size - kept, status.log.as_deref().unwrap_or_default());
        Ok(format!("{head}[{cut} bytes left out; the full output is in {log}]\n{tail}"))
    }
}

fn end_line(mut text: String) -> String {
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

fn describe_background(status: &JobStatus) -> String {
    let (process, log) = (status.process, status.log.as_deref().unwrap_or_default());

    format!(
        "Running in the background as process group {process}. Its output goes to {log}: read that file to \
         check on it. Stop it with `kill -- -{process}`."
    )
}

fn describe_end(state: &JobState, seconds: u32) -> String {
    match state {
        JobState::Running => "still running".to_owned(),
        JobState::Exited { code } => format!("exit code {code}"),
        JobState::Killed { signal } => format!("stopped by signal {signal}"),
        JobState::TimedOut => format!(
            "stopped after {seconds} seconds; set `timeout_seconds` higher or run it with `background`"
        ),
        JobState::Stopped => "stopped".to_owned(),
        JobState::Flooded => "stopped because it printed too much".to_owned(),
        JobState::DiskFull => "stopped because the disk is full".to_owned(),
    }
}

impl Tool for Shell {
    const NAME: &'static str = "shell";
    type Args = ShellCommand;
    type Output = String;
    type Error = ToolExecutionError;

    fn description(&self) -> String {
        "Run a command on your own computer, starting in your home folder. Files there stay between turns \
         and conversations. Each call is a fresh shell without input, and returns the output and exit code. \
         Long output is cut in the middle, and the result names the file that holds all of it. Set \
         `background` for servers and for work that takes longer than you want to wait."
            .to_owned()
    }

    fn parameters(&self) -> Value {
        args_schema::<ShellCommand>()
    }

    async fn call(&self, _: &mut ToolContext, wanted: ShellCommand) -> Result<String, ToolExecutionError> {
        self.run(wanted).await.map_err(explain)
    }
}
