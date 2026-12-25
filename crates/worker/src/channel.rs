use std::future::pending;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use reqwest::redirect::Policy;
use reqwest::{Client, Method, RequestBuilder, StatusCode};
use tanuki_protocol::{Assignment, Progress, Receipt, RuntimeEvent};
use thiserror::Error;
use tokio::sync::Mutex;
use tokio::task::JoinError;
use tokio::time::sleep;

use crate::activity::Narrator;

const ATTEMPTS: [Duration; 4] =
    [Duration::ZERO, Duration::from_millis(250), Duration::from_secs(1), Duration::from_secs(2)];
const HEARTBEAT: Duration = Duration::from_secs(5);
const ACTIVITY_INTERVAL: Duration = Duration::from_millis(400);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, Error)]
pub enum ChannelError {
    #[error("the HTTP client couldn't start: {0}")]
    Client(#[source] reqwest::Error),
    #[error("Core couldn't be reached: {0}")]
    Unreachable(#[source] reqwest::Error),
    #[error("Core refused the request with status {0}")]
    Refused(StatusCode),
    #[error("Core sent a reply the worker can't read: {0}")]
    Unreadable(#[from] serde_json::Error),
    #[error("Core acknowledged event {received} instead of {sent}")]
    Sequence { sent: u64, received: u64 },
    #[error("Core didn't acknowledge the event")]
    Unacknowledged,
    #[error("the event was abandoned: {0}")]
    Abandoned(#[from] JoinError),
}

pub fn http_client() -> Result<Client, ChannelError> {
    Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(ChannelError::Client)
}

pub async fn exchange(request: RequestBuilder) -> Result<Option<Bytes>, ChannelError> {
    let unreachable = |error: reqwest::Error| ChannelError::Unreachable(error.without_url());

    let response = request.send().await.map_err(unreachable)?;
    let status = response.status();
    let body = response.bytes().await.map_err(unreachable)?;

    match status {
        StatusCode::NO_CONTENT => Ok(None),
        _ if status.is_success() => Ok(Some(body)),
        _ => Err(ChannelError::Refused(status)),
    }
}

#[derive(Clone)]
pub struct Channel(Arc<Connection>);

struct Connection {
    client: Client,
    url: String,
    narrator: Narrator,
    assignment: Assignment,
    sequence: Mutex<u64>,
}

impl Channel {
    pub fn new(client: Client, endpoint: &str, assignment: Assignment, sequence: u64) -> Self {
        Self(Arc::new(Connection {
            client,
            url: format!("{endpoint}/{}", assignment.execution),
            narrator: Narrator::new(assignment.live),
            assignment,
            sequence: Mutex::new(sequence),
        }))
    }

    pub fn assignment(&self) -> &Assignment {
        &self.0.assignment
    }

    pub fn narrator(&self) -> &Narrator {
        &self.0.narrator
    }

    pub fn mcp_url(&self) -> String {
        format!("{}/mcp", self.0.url)
    }

    pub async fn sequence(&self) -> u64 {
        *self.0.sequence.lock().await
    }

    pub async fn advance(&self, sequence: u64) {
        *self.0.sequence.lock().await = sequence;
    }

    pub async fn send(&self, progress: Progress) -> Result<Receipt, ChannelError> {
        let connection = Arc::clone(&self.0);
        tokio::spawn(async move { connection.deliver(progress).await }).await?
    }

    pub async fn beat(&self) -> ChannelError {
        loop {
            sleep(HEARTBEAT).await;

            if let Err(error) = self.send(Progress::Heartbeat).await {
                return error;
            }
        }
    }

    pub async fn narrate(&self) -> ChannelError {
        let mut story = self.narrator().follow();

        loop {
            let Some(activity) = story.next().await else {
                return pending().await;
            };

            if let Err(error) = self.send(Progress::Activity(activity)).await {
                return error;
            }

            sleep(ACTIVITY_INTERVAL).await;
        }
    }

    pub fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.0.request(method, path)
    }

    pub fn call_tools(&self) -> RequestBuilder {
        self.0.client.post(self.mcp_url()).bearer_auth(&self.assignment().tools_token)
    }

    pub async fn collect_instructions(&self) -> Result<String, ChannelError> {
        let instructions = self.assignment().instructions.clone();
        if !self.assignment().computer {
            return Ok(instructions);
        }

        let extra = self.send(Progress::Ready).await?.instructions;
        let instructions = [Some(instructions), extra];
        Ok(instructions.into_iter().flatten().collect::<Vec<_>>().join("\n\n"))
    }
}

impl Connection {
    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.client.request(method, format!("{}/{path}", self.url)).bearer_auth(&self.assignment.lease)
    }

    async fn deliver(&self, progress: Progress) -> Result<Receipt, ChannelError> {
        let mut sequence = self.sequence.lock().await;
        let event = RuntimeEvent { sequence: *sequence + 1, progress };

        for delay in ATTEMPTS {
            sleep(delay).await;

            match self.post(&event).await {
                Ok(receipt) if receipt.sequence == event.sequence => {
                    *sequence = receipt.sequence;
                    return Ok(receipt);
                }
                Ok(receipt) => {
                    return Err(ChannelError::Sequence { sent: event.sequence, received: receipt.sequence });
                }
                Err(ChannelError::Unreachable(_)) => {}
                Err(error) => return Err(error),
            }
        }

        Err(ChannelError::Unacknowledged)
    }

    async fn post(&self, event: &RuntimeEvent) -> Result<Receipt, ChannelError> {
        let reply = exchange(self.request(Method::POST, "events").json(event)).await?;

        Ok(serde_json::from_slice(&reply.unwrap_or_default())?)
    }
}
