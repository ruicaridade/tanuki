use std::sync::Arc;
use std::time::Duration;

use bytes::{Bytes, BytesMut};
use serde::Serialize;
use serde::de::DeserializeOwned;
use tanuki_protocol::{JobKind, JobRead, JobStart, JobStream, LONGEST_WAIT_SECONDS};
use thiserror::Error;
use tokio::time::timeout;
use tokio_util::task::AbortOnDropHandle;
use uuid::Uuid;

use super::relay::relay_tools;
use crate::channel::Channel;
use crate::computer::{Computer, ComputerError, line};

const LONGEST_LINE: usize = 16 * 1024 * 1024;
const GRACE: Duration = Duration::from_secs(5);

#[derive(Debug, Error)]
pub enum ProcessError {
    #[error("{program} couldn't start: {error}")]
    Start { program: &'static str, error: ComputerError },
    #[error("{program} disconnected: {errors}")]
    Disconnected { program: &'static str, errors: String },
    #[error("{program}'s connection broke: {error}")]
    Broken { program: &'static str, error: ComputerError },
    #[error("{program} sent a line that is too long")]
    TooLong { program: &'static str },
    #[error("{program} sent a message the worker can't read: {error}")]
    Unreadable { program: &'static str, error: serde_json::Error },
}

pub struct JsonLines {
    program: &'static str,
    link: Option<Link>,
    farewell: Option<Bytes>,
}

struct Link {
    job: Uuid,
    computer: Arc<Computer>,
    written: u64,
    read: u64,
    unread: BytesMut,
    errors: String,
    ended: bool,
    _tools: AbortOnDropHandle<()>,
}

impl JsonLines {
    pub async fn start(
        program: &'static str,
        channel: &Channel,
        computer: Arc<Computer>,
        start: JobStart,
    ) -> Result<Self, ProcessError> {
        let failed = |error| ProcessError::Start { program, error };
        let start = JobStart { kind: JobKind::Agent, turn: Some(computer.turn()), ..start };
        let job = Uuid::new_v4();

        computer.end_turn().await.map_err(failed)?;
        computer.start(job, &start).await.map_err(failed)?;
        let tools = tokio::spawn(relay_tools(channel.clone(), computer.clone(), job));

        let link = Link {
            job,
            computer,
            written: 0,
            read: 0,
            unread: BytesMut::new(),
            errors: String::new(),
            ended: false,
            _tools: AbortOnDropHandle::new(tools),
        };
        Ok(Self { program, link: Some(link), farewell: None })
    }

    pub async fn write(&mut self, message: &impl Serialize) -> Result<(), ProcessError> {
        let program = self.program;
        let line = self.encode(message)?;

        self.link()?.write(line, false).await.map_err(|error| ProcessError::Broken { program, error })
    }

    pub async fn read<Message: DeserializeOwned>(&mut self) -> Result<Message, ProcessError> {
        let program = self.program;
        let link = self.link()?;
        let mut searched = 0;

        loop {
            if let Some(end) = link.unread[searched..].iter().position(|byte| *byte == b'\n') {
                let line = link.unread.split_to(searched + end + 1);
                return serde_json::from_slice(&line)
                    .map_err(|error| ProcessError::Unreadable { program, error });
            }
            searched = link.unread.len();

            if searched > LONGEST_LINE {
                return Err(ProcessError::TooLong { program });
            }
            if link.ended {
                return Err(ProcessError::Disconnected { program, errors: link.errors.clone() });
            }
            link.fetch().await.map_err(|error| ProcessError::Broken { program, error })?;
        }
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

    fn encode(&self, message: &impl Serialize) -> Result<Bytes, ProcessError> {
        line(message).map_err(|error| ProcessError::Unreadable { program: self.program, error })
    }

    fn link(&mut self) -> Result<&mut Link, ProcessError> {
        let program = self.program;
        self.link.as_mut().ok_or(ProcessError::Disconnected { program, errors: String::new() })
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
    async fn write(&mut self, content: Bytes, close: bool) -> Result<(), ComputerError> {
        let size = content.len() as u64;
        self.computer.write(self.job, JobStream::Output, self.written, content, close).await?;
        self.written += size;
        Ok(())
    }

    async fn fetch(&mut self) -> Result<(), ComputerError> {
        let wanted = JobRead { from: self.read, wait: LONGEST_WAIT_SECONDS, ..JobRead::default() };
        let (status, content) = self.computer.read(self.job, &wanted).await?;

        self.read += content.len() as u64;
        self.unread.extend_from_slice(&content);
        self.ended = !status.is_running() && self.read >= status.size;
        self.errors = status.errors;
        Ok(())
    }

    async fn close(mut self, farewell: Option<Bytes>) {
        let ending = async {
            self.write(farewell.unwrap_or_default(), true).await?;

            while !self.ended {
                self.fetch().await?;
            }
            Ok::<_, ComputerError>(())
        };

        timeout(GRACE, ending).await.ok();
        self.computer.stop(self.job).await;
    }
}
