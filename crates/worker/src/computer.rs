use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use reqwest::header::CONTENT_TYPE;
use reqwest::{Method, RequestBuilder, StatusCode};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tanuki_protocol::{
    ComputerReadiness, FileToolCall, JOB_HEADER, JobEnd, JobRead, JobStart, JobState, JobStatus, JobStream,
    JobWrite,
};
use thiserror::Error;
use tokio::time::{Instant, sleep};
use uuid::Uuid;

use crate::channel::{Channel, ChannelError};
use crate::skills::SkillBundle;

const ATTEMPTS: u32 = 5;
const PAUSE: Duration = Duration::from_secs(1);
const WAKE_LIMIT: Duration = Duration::from_secs(900);
const JSON: &str = "application/json";

#[derive(Debug, Error)]
pub enum ComputerError {
    #[error(transparent)]
    Channel(#[from] ChannelError),
    #[error("the computer can't be used: {0}")]
    Unavailable(String),
    #[error("the computer didn't start in time")]
    TooSlow,
    #[error("the computer stopped answering, so check whether this happened before you try it again")]
    Unanswered,
    #[error("the computer restarted, which stopped what was running")]
    Restarted,
    #[error("{reason}")]
    Refused { status: StatusCode, reason: String },
    #[error("the computer sent a reply the worker can't read: {0}")]
    Unreadable(#[from] serde_json::Error),
}

struct Reply {
    job: Option<JobStatus>,
    body: Bytes,
}

enum Attempt {
    Answered(Reply),
    Asleep,
    Lost,
}

#[derive(Clone)]
pub struct Computer {
    channel: Channel,
    pub skills: Option<Arc<SkillBundle>>,
}

impl Computer {
    pub fn new(channel: Channel, skills: Option<Arc<SkillBundle>>) -> Self {
        Self { channel, skills }
    }

    pub fn turn(&self) -> Uuid {
        self.channel.assignment().execution
    }

    pub async fn place_skills(&self) -> Result<(), ComputerError> {
        let Some(skills) = &self.skills else {
            return Ok(());
        };
        let path = format!("computer/skills/{}", skills.digest);
        let place = |method| self.channel.request(method, &path).header(CONTENT_TYPE, JSON);

        match self.ask(|| place(Method::GET), true).await {
            Err(ComputerError::Refused { status: StatusCode::NOT_FOUND, .. }) => {
                self.ask(|| place(Method::PUT).body(skills.content.clone()), true).await?;
                Ok(())
            }
            known => known.map(drop),
        }
    }

    pub async fn start(&self, job: Uuid, start: &JobStart) -> Result<JobStatus, ComputerError> {
        let path = format!("computer/jobs/{job}");
        let reply = self.ask(|| self.channel.request(Method::PUT, &path).json(start), true).await?;
        Ok(serde_json::from_slice(&reply.body)?)
    }

    pub async fn read(&self, job: Uuid, wanted: &JobRead) -> Result<(JobStatus, Bytes), ComputerError> {
        let path = format!("computer/jobs/{job}/output");
        let reply = self.ask(|| self.channel.request(Method::GET, &path).query(wanted), true).await;
        let reply = reply.map_err(restarted)?;

        Ok((reply.job.ok_or(ComputerError::Unanswered)?, reply.body))
    }

    pub async fn write(
        &self,
        job: Uuid,
        stream: JobStream,
        at: u64,
        content: Bytes,
        close: bool,
    ) -> Result<(), ComputerError> {
        let path = format!("computer/jobs/{job}/input");
        let target = JobWrite { stream, at, close };
        let write = || self.channel.request(Method::POST, &path).query(&target).body(content.clone());

        self.ask(write, true).await.map_err(restarted)?;
        Ok(())
    }

    pub async fn stop(&self, job: Uuid) {
        self.channel.request(Method::DELETE, &format!("computer/jobs/{job}")).send().await.ok();
    }

    pub async fn end_turn(&self) -> Result<(), ComputerError> {
        let end = JobEnd { turn: self.turn() };
        self.ask(|| self.channel.request(Method::DELETE, "computer/jobs").query(&end), true).await?;
        Ok(())
    }

    pub async fn end_turn_if_awake(&self) {
        let end = JobEnd { turn: self.turn() };
        self.channel.request(Method::DELETE, "computer/jobs").query(&end).send().await.ok();
    }

    pub async fn call_tool<Answer: DeserializeOwned>(
        &self,
        name: &str,
        arguments: Value,
        repeatable: bool,
    ) -> Result<Answer, ComputerError> {
        let call = FileToolCall { turn: self.turn(), arguments };
        let path = format!("computer/tools/{name}");
        let reply = self.ask(|| self.channel.request(Method::POST, &path).json(&call), repeatable).await?;

        Ok(serde_json::from_slice(&reply.body)?)
    }

    pub async fn succeeds(&self, arguments: impl IntoIterator<Item = String>) -> Result<bool, ComputerError> {
        let job = Uuid::new_v4();
        let start = JobStart {
            arguments: arguments.into_iter().collect(),
            turn: Some(self.turn()),
            ..JobStart::default()
        };
        let mut status = self.start(job, &start).await?;

        while status.is_running() {
            let wanted = JobRead { from: status.size, wait: 10, ..JobRead::default() };
            status = self.read(job, &wanted).await?.0;
        }
        Ok(status.state == JobState::Exited { code: 0 })
    }

    async fn ask(
        &self,
        request: impl Fn() -> RequestBuilder,
        repeatable: bool,
    ) -> Result<Reply, ComputerError> {
        let (mut lost, mut deadline) = (0, None);

        loop {
            match attempt(request()).await? {
                Attempt::Answered(reply) => return Ok(reply),
                Attempt::Asleep => {
                    if deadline.is_some() {
                        sleep(PAUSE).await;
                    }
                    self.wake(*deadline.get_or_insert_with(|| Instant::now() + WAKE_LIMIT)).await?;
                }
                Attempt::Lost => {
                    lost += 1;
                    if !repeatable || lost >= ATTEMPTS {
                        return Err(ComputerError::Unanswered);
                    }
                    sleep(PAUSE).await;
                }
            }
        }
    }

    async fn wake(&self, deadline: Instant) -> Result<(), ComputerError> {
        while Instant::now() < deadline {
            let readiness = match attempt(self.channel.request(Method::POST, "computer")).await? {
                Attempt::Answered(reply) => serde_json::from_slice(&reply.body)?,
                Attempt::Asleep | Attempt::Lost => ComputerReadiness::Starting,
            };

            match readiness {
                ComputerReadiness::Refused { reason } => return Err(ComputerError::Unavailable(reason)),
                ComputerReadiness::Ready => return Ok(()),
                ComputerReadiness::Starting | ComputerReadiness::Waiting => sleep(PAUSE).await,
            }
        }

        Err(ComputerError::TooSlow)
    }
}

async fn attempt(request: RequestBuilder) -> Result<Attempt, ComputerError> {
    let Ok(response) = request.send().await else {
        return Ok(Attempt::Lost);
    };
    let status = response.status();
    let job = response.headers().get(JOB_HEADER).and_then(|status| status.to_str().ok());
    let job = job.map(serde_json::from_str).transpose()?;
    let Ok(body) = response.bytes().await else {
        return Ok(Attempt::Lost);
    };

    match status {
        status if status.is_success() => Ok(Attempt::Answered(Reply { job, body })),
        StatusCode::SERVICE_UNAVAILABLE => Ok(Attempt::Asleep),
        StatusCode::BAD_GATEWAY => Ok(Attempt::Lost),
        StatusCode::UNAUTHORIZED => Err(ChannelError::Refused(status).into()),
        status => Err(ComputerError::Refused { status, reason: String::from_utf8_lossy(&body).into_owned() }),
    }
}

fn restarted(error: ComputerError) -> ComputerError {
    match error {
        ComputerError::Refused { status: StatusCode::NOT_FOUND, .. } => ComputerError::Restarted,
        other => other,
    }
}

pub fn line(message: &impl Serialize) -> Result<Bytes, serde_json::Error> {
    let mut line = serde_json::to_vec(message)?;
    line.push(b'\n');
    Ok(line.into())
}
