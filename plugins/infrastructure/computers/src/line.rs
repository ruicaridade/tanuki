use std::net::SocketAddr;
use std::time::Duration;

use bytes::Bytes;
use futures::StreamExt;
use moka::future::Cache;
use reqwest::header::{CONNECTION, SEC_WEBSOCKET_ACCEPT, SEC_WEBSOCKET_KEY, SEC_WEBSOCKET_VERSION, UPGRADE};
use reqwest::{Certificate, Client, Response, StatusCode, Upgraded};
use tanuki::Result;
use tanuki::protocol::{
    COMPUTER_VERSION, ComputerHealth, JOB_HEADER, JobEnd, JobRead, JobStart, JobStatus, LARGEST_FILE,
    LARGEST_FRAME, LARGEST_READ, LONGEST_WAIT_SECONDS,
};
use tanuki::services::{ComputerReply, ComputerRequest};
use tanuki::transfers::{TransferBudget, reserved};
use tanuki::uuid::Uuid;
use tokio::time::timeout;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::client::generate_key;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};

use crate::access::SERVER_NAME;
use crate::errors::ComputerError;

const CONNECT_LIMIT: Duration = Duration::from_secs(3);
const HEALTH_LIMIT: Duration = Duration::from_secs(5);
const MEASURE_LIMIT: Duration = Duration::from_secs(60);
const REQUEST_LIMIT: Duration = Duration::from_secs(120);
const LINES_KEPT: u64 = 256;
const LARGEST_ANSWER: usize = 64 * 1024;
const LARGEST_READ_ANSWER: usize = LARGEST_READ + LARGEST_ANSWER;

pub type View = WebSocketStream<Upgraded>;

#[derive(Clone)]
pub struct Line {
    client: Client,
    viewing: Client,
    base: String,
    token: String,
    transfers: TransferBudget,
}

pub struct Lines {
    known: Cache<String, Line>,
    transfers: TransferBudget,
}

impl Default for Lines {
    fn default() -> Self {
        Self { known: Cache::new(LINES_KEPT), transfers: TransferBudget::default() }
    }
}

impl Lines {
    pub async fn open(&self, address: &str, certificate: &str, token: String) -> Result<Line> {
        if let Some(line) = self.known.get(&token).await {
            return Ok(line);
        }

        let line = Line { transfers: self.transfers.clone(), ..Line::open(address, certificate, token)? };
        self.known.insert(line.token.clone(), line.clone()).await;
        Ok(line)
    }
}

impl Line {
    pub fn open(address: &str, certificate: &str, token: String) -> Result<Self> {
        let address: SocketAddr = address
            .parse()
            .map_err(|_| ComputerError::Host(format!("the computer has no usable address: {address}")))?;
        let certificate =
            Certificate::from_pem(certificate.as_bytes()).map_err(ComputerError::Unreachable)?;

        let trusting = || {
            Client::builder()
                .no_proxy()
                .https_only(true)
                .tls_certs_only([certificate.clone()])
                .resolve(SERVER_NAME, address)
                .connect_timeout(CONNECT_LIMIT)
        };

        Ok(Self {
            client: trusting().timeout(REQUEST_LIMIT).build().map_err(ComputerError::Unreachable)?,
            viewing: trusting().http1_only().build().map_err(ComputerError::Unreachable)?,
            base: format!("https://{SERVER_NAME}:{}", address.port()),
            token,
            transfers: TransferBudget::default(),
        })
    }

    fn url(&self, path: &str) -> String {
        format!("{}/{path}", self.base)
    }

    pub async fn health(&self, measure: bool) -> Result<ComputerHealth> {
        let limit = if measure { MEASURE_LIMIT } else { HEALTH_LIMIT };
        let path = format!("health?measure={measure}");
        let request = self.client.get(self.url(&path)).bearer_auth(&self.token).timeout(limit);
        let reply = checked(request.send().await.map_err(unreachable)?).await?;
        let health: ComputerHealth = serde_json::from_slice(&take(reply, LARGEST_ANSWER).await?)?;

        if health.version != COMPUTER_VERSION {
            let reason = "the computer's image doesn't match this version of Tanuki".to_owned();
            return Err(ComputerError::Host(reason).into());
        }

        Ok(health)
    }

    pub async fn send(&self, request: ComputerRequest) -> Result<ComputerReply> {
        let sent = self
            .client
            .request(request.method, self.url(&request.path))
            .bearer_auth(&self.token)
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(request.body)
            .send();
        let reply = sent.await.map_err(unreachable)?;
        let (status, job) = (reply.status(), reply.headers().get(JOB_HEADER).cloned());
        let announced = reply.content_length().and_then(|size| usize::try_from(size).ok());
        let limit = announced.unwrap_or(LARGEST_FILE).min(LARGEST_FILE);

        let reservation = self.transfers.reserve(if limit > LARGEST_READ { limit } else { 0 }).await;
        let content = take(reply, limit).await?;
        let body = if content.len() > LARGEST_READ { reserved(content, reservation) } else { content };
        Ok(ComputerReply { status, job, body })
    }

    pub async fn view(&self) -> Result<View> {
        let key = generate_key();
        let request = self
            .viewing
            .get(self.url("browser/view"))
            .bearer_auth(&self.token)
            .header(CONNECTION, "upgrade")
            .header(UPGRADE, "websocket")
            .header(SEC_WEBSOCKET_VERSION, "13")
            .header(SEC_WEBSOCKET_KEY, &key);
        let late = |_| ComputerError::View("it took too long to answer".to_owned());
        let reply = timeout(HEALTH_LIMIT, request.send()).await.map_err(late)?.map_err(unreachable)?;

        let accepted = reply.headers().get(SEC_WEBSOCKET_ACCEPT).map(|accepted| accepted.as_bytes());
        if reply.status() != StatusCode::SWITCHING_PROTOCOLS
            || accepted != Some(derive_accept_key(key.as_bytes()).as_bytes())
        {
            return Err(ComputerError::View(format!("the computer answered {}", reply.status())).into());
        }

        let limits = WebSocketConfig::default()
            .max_message_size(Some(LARGEST_FRAME))
            .max_frame_size(Some(LARGEST_FRAME));
        let stream = reply.upgrade().await.map_err(unreachable)?;
        Ok(WebSocketStream::from_raw_socket(stream, Role::Client, Some(limits)).await)
    }

    pub async fn end_turn(&self, turn: Uuid) -> Result {
        let request = self.client.delete(self.url("jobs")).query(&JobEnd { turn }).timeout(HEALTH_LIMIT);
        checked(request.bearer_auth(&self.token).send().await.map_err(unreachable)?).await?;
        Ok(())
    }

    pub async fn start(&self, job: Uuid, start: &JobStart) -> Result<JobStatus> {
        let request = self.client.put(self.url(&format!("jobs/{job}"))).bearer_auth(&self.token).json(start);
        let reply = checked(request.send().await.map_err(unreachable)?).await?;
        Ok(serde_json::from_slice(&take(reply, LARGEST_ANSWER).await?)?)
    }

    pub async fn stop(&self, job: Uuid) -> Result {
        let request = self.client.delete(self.url(&format!("jobs/{job}"))).timeout(HEALTH_LIMIT);
        checked(request.bearer_auth(&self.token).send().await.map_err(unreachable)?).await?;
        Ok(())
    }

    pub async fn read(&self, job: Uuid, from: u64, wait: bool) -> Result<(JobStatus, Vec<u8>)> {
        let wait = if wait { LONGEST_WAIT_SECONDS } else { 0 };
        let wanted = JobRead { from, wait, ..JobRead::default() };
        let request =
            self.client.get(self.url(&format!("jobs/{job}/output"))).bearer_auth(&self.token).query(&wanted);
        let reply = checked(request.send().await.map_err(unreachable)?).await?;

        let status = reply.headers().get(JOB_HEADER).and_then(|status| status.to_str().ok());
        let status = serde_json::from_str(status.unwrap_or_default())?;
        Ok((status, take(reply, LARGEST_READ_ANSWER).await?.into()))
    }
}

async fn take(reply: Response, limit: usize) -> Result<Bytes> {
    let mut parts = reply.bytes_stream();
    let mut content = Vec::new();

    while let Some(part) = parts.next().await {
        let part = part.map_err(unreachable)?;
        if content.len() + part.len() > limit {
            return Err(ComputerError::Host("the computer's answer is too long".to_owned()).into());
        }
        content.extend_from_slice(&part);
    }

    Ok(content.into())
}

async fn checked(reply: Response) -> Result<Response> {
    let status = reply.status();
    if status.is_success() {
        return Ok(reply);
    }

    let reason = take(reply, LARGEST_ANSWER).await.unwrap_or_default();
    let reason = String::from_utf8_lossy(&reason).into_owned();
    Err(ComputerError::Refused { status: status.as_u16(), reason }.into())
}

fn unreachable(error: reqwest::Error) -> ComputerError {
    ComputerError::Unreachable(error.without_url())
}
