use std::env;
use std::io;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use futures::{SinkExt, StreamExt};
use serde::Serialize;
use serde::de::DeserializeOwned;
use thiserror::Error;
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::time::timeout;
use tokio_util::codec::{FramedRead, FramedWrite, LinesCodec, LinesCodecError};

const LONGEST_LINE: usize = 16 * 1024 * 1024;
const GRACE: Duration = Duration::from_secs(3);
const PRIVATE_VARIABLES: &str = "TANUKI_";

#[derive(Debug, Error)]
pub enum ProcessError {
    #[error("{program} couldn't start: {error}")]
    Start { program: &'static str, error: io::Error },
    #[error("{program} disconnected")]
    Disconnected { program: &'static str },
    #[error("{program}'s connection broke: {error}")]
    Broken {
        program: &'static str,
        error: LinesCodecError,
    },
    #[error("{program} sent a message the worker can't read: {error}")]
    Unreadable {
        program: &'static str,
        error: serde_json::Error,
    },
}

pub fn child(program: impl AsRef<Path>, folder: &Path) -> Command {
    let mut command = Command::new(program.as_ref());
    command.current_dir(folder).env("PWD", folder);

    for (name, _) in env::vars_os() {
        if name.to_string_lossy().starts_with(PRIVATE_VARIABLES) {
            command.env_remove(name);
        }
    }

    command
}

pub struct JsonLines {
    program: &'static str,
    link: Option<Link>,
    farewell: Option<String>,
}

struct Link {
    child: Child,
    input: FramedWrite<ChildStdin, LinesCodec>,
    output: FramedRead<ChildStdout, LinesCodec>,
}

impl JsonLines {
    pub fn start(program: &'static str, mut command: Command) -> Result<Self, ProcessError> {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| ProcessError::Start { program, error })?;

        let link = match (child.stdin.take(), child.stdout.take()) {
            (Some(input), Some(output)) => Link {
                child,
                input: FramedWrite::new(input, LinesCodec::new()),
                output: FramedRead::new(output, LinesCodec::new_with_max_length(LONGEST_LINE)),
            },
            _ => return Err(ProcessError::Disconnected { program }),
        };

        Ok(Self {
            program,
            link: Some(link),
            farewell: None,
        })
    }

    pub async fn write(&mut self, message: &impl Serialize) -> Result<(), ProcessError> {
        let program = self.program;
        let line = self.encode(message)?;

        self.link()?
            .input
            .send(line)
            .await
            .map_err(|error| ProcessError::Broken { program, error })
    }

    pub async fn read<Message: DeserializeOwned>(&mut self) -> Result<Message, ProcessError> {
        let program = self.program;
        let line = self
            .link()?
            .output
            .next()
            .await
            .ok_or(ProcessError::Disconnected { program })?
            .map_err(|error| ProcessError::Broken { program, error })?;

        serde_json::from_str(&line).map_err(|error| ProcessError::Unreadable { program, error })
    }

    pub fn say_when_dropped(&mut self, message: &impl Serialize) -> Result<(), ProcessError> {
        self.farewell = Some(self.encode(message)?);
        Ok(())
    }

    pub async fn close(mut self) {
        if let Some(link) = self.link.take() {
            link.close(None).await;
        }
    }

    fn encode(&self, message: &impl Serialize) -> Result<String, ProcessError> {
        serde_json::to_string(message).map_err(|error| ProcessError::Unreadable {
            program: self.program,
            error,
        })
    }

    fn link(&mut self) -> Result<&mut Link, ProcessError> {
        self.link.as_mut().ok_or(ProcessError::Disconnected {
            program: self.program,
        })
    }
}

impl Drop for JsonLines {
    fn drop(&mut self) {
        if let Some(link) = self.link.take() {
            tokio::spawn(link.close(self.farewell.take()));
        }
    }
}

impl Link {
    async fn close(mut self, farewell: Option<String>) {
        let ending = async {
            if let Some(line) = farewell {
                self.input.send(line).await.ok();
            }
            drop(self.input);

            while self.output.next().await.is_some() {}
            self.child.wait().await.ok();
        };

        timeout(GRACE, ending).await.ok();
    }
}
