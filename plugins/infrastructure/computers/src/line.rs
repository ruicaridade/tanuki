use std::error::Error as StandardError;
use std::sync::Arc;
use std::time::Duration;

use axum::http::header::{
    AUTHORIZATION, CONNECTION, CONTENT_LENGTH, CONTENT_TYPE, SEC_WEBSOCKET_ACCEPT, SEC_WEBSOCKET_KEY,
    SEC_WEBSOCKET_VERSION, UPGRADE,
};
use axum::http::request::Builder;
use axum::http::{Method, Request, Response, StatusCode};
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::upgrade::Upgraded;
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::client::legacy::{Client, Error as CallError};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use moka::future::Cache;
use rustls::crypto::aws_lc_rs;
use rustls::pki_types::CertificateDer;
use rustls::pki_types::pem::PemObject;
use rustls::{ClientConfig, RootCertStore};
use tanuki::Result;
use tanuki::protocol::{
    COMPUTER_VERSION, ComputerHealth, JOB_HEADER, JobStart, JobStatus, LARGEST_FILE, LARGEST_FRAME,
    LARGEST_READ, LONGEST_WAIT_SECONDS, MachineName,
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
use crate::adapter::Adapter;
use crate::dial::Dialer;
use crate::errors::ComputerError;

const HEALTH_LIMIT: Duration = Duration::from_secs(10);
const MEASURE_LIMIT: Duration = Duration::from_secs(60);
const PULSE: Duration = Duration::from_secs(10);
const IDLE_KEPT: Duration = Duration::from_secs(60);
const REQUEST_LIMIT: Duration = Duration::from_secs(120);
const LINES_KEPT: u64 = 256;
const LARGEST_ANSWER: usize = 64 * 1024;
const LARGEST_READ_ANSWER: usize = LARGEST_READ + LARGEST_ANSWER;

const JSON: &str = "application/json";

pub type View = WebSocketStream<TokioIo<Upgraded>>;
type Caller = Client<HttpsConnector<Dialer>, Full<Bytes>>;

#[derive(Clone)]
pub struct Line {
    calling: Caller,
    viewing: Caller,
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
    pub async fn open(
        &self,
        adapter: &Arc<Adapter>,
        name: MachineName,
        certificate: &str,
        token: String,
    ) -> Result<Line> {
        if let Some(line) = self.known.get(&token).await {
            return Ok(line);
        }

        let line = Line::open(adapter, name, certificate, token)?;
        let line = Line { transfers: self.transfers.clone(), ..line };
        self.known.insert(line.token.clone(), line.clone()).await;
        Ok(line)
    }
}

impl Line {
    pub fn open(adapter: &Arc<Adapter>, name: MachineName, certificate: &str, token: String) -> Result<Self> {
        let trusted = trusting(certificate)?;
        let dialer = Dialer { adapter: adapter.clone(), name };
        let connector = || HttpsConnectorBuilder::new().with_tls_config(trusted.clone()).https_only();
        let client = || {
            let mut client = Client::builder(TokioExecutor::new());
            client.timer(TokioTimer::new()).pool_timer(TokioTimer::new()).pool_idle_timeout(IDLE_KEPT);
            client
        };

        Ok(Self {
            calling: client()
                .http2_keep_alive_interval(PULSE)
                .http2_keep_alive_timeout(PULSE)
                .build(connector().enable_all_versions().wrap_connector(dialer.clone())),
            viewing: client().build(connector().enable_http1().wrap_connector(dialer)),
            token,
            transfers: TransferBudget::default(),
        })
    }

    fn request(&self, method: Method, path: &str) -> Builder {
        Request::builder()
            .method(method)
            .uri(format!("https://{SERVER_NAME}/{path}"))
            .header(AUTHORIZATION, format!("Bearer {}", self.token))
    }

    async fn call(&self, request: Builder, body: Bytes, limit: Duration) -> Result<Response<Incoming>> {
        let request = request.body(Full::new(body)).map_err(ComputerError::Request)?;
        let answered = timeout(limit, self.calling.request(request)).await;
        Ok(answered.map_err(|_| too_slow())?.map_err(failed)?)
    }

    pub async fn health(&self, measure: bool) -> Result<ComputerHealth> {
        let limit = if measure { MEASURE_LIMIT } else { HEALTH_LIMIT };
        let request = self.request(Method::GET, &format!("health?measure={measure}"));
        let reply = checked(self.call(request, Bytes::new(), limit).await?).await?;
        let health: ComputerHealth = serde_json::from_slice(&take(reply, LARGEST_ANSWER).await?)?;

        if health.version != COMPUTER_VERSION {
            let reason = "the computer's image doesn't match this version of Tanuki".to_owned();
            return Err(ComputerError::Computer(reason).into());
        }

        Ok(health)
    }

    pub async fn send(&self, request: ComputerRequest) -> Result<ComputerReply> {
        let sent = self.request(request.method, &request.path).header(CONTENT_TYPE, JSON);
        let reply = self.call(sent, request.body, REQUEST_LIMIT).await?;
        let (status, job) = (reply.status(), reply.headers().get(JOB_HEADER).cloned());
        let announced = reply.headers().get(CONTENT_LENGTH).and_then(|size| size.to_str().ok()?.parse().ok());
        let limit = announced.unwrap_or(LARGEST_FILE).min(LARGEST_FILE);

        let reservation = self.transfers.reserve(if limit > LARGEST_READ { limit } else { 0 }).await;
        let content = take(reply, limit).await?;
        let body = if content.len() > LARGEST_READ { reserved(content, reservation) } else { content };
        Ok(ComputerReply { status, job, body })
    }

    pub async fn view(&self) -> Result<View> {
        let key = generate_key();
        let request = self
            .request(Method::GET, "browser/view")
            .header(CONNECTION, "upgrade")
            .header(UPGRADE, "websocket")
            .header(SEC_WEBSOCKET_VERSION, "13")
            .header(SEC_WEBSOCKET_KEY, &key)
            .body(Full::default())
            .map_err(ComputerError::Request)?;
        let answered = timeout(HEALTH_LIMIT, self.viewing.request(request)).await;
        let mut reply = answered.map_err(|_| too_slow())?.map_err(failed)?;

        let accepted = reply.headers().get(SEC_WEBSOCKET_ACCEPT).map(|accepted| accepted.as_bytes());
        if reply.status() != StatusCode::SWITCHING_PROTOCOLS
            || accepted != Some(derive_accept_key(key.as_bytes()).as_bytes())
        {
            return Err(ComputerError::View(format!("the computer answered {}", reply.status())).into());
        }

        let limits = WebSocketConfig::default()
            .max_message_size(Some(LARGEST_FRAME))
            .max_frame_size(Some(LARGEST_FRAME));
        let stream = hyper::upgrade::on(&mut reply).await.map_err(broken)?;
        Ok(WebSocketStream::from_raw_socket(TokioIo::new(stream), Role::Client, Some(limits)).await)
    }

    pub async fn end_turn(&self, turn: Uuid) -> Result {
        let request = self.request(Method::DELETE, &format!("jobs?turn={turn}"));
        checked(self.call(request, Bytes::new(), HEALTH_LIMIT).await?).await?;
        Ok(())
    }

    pub async fn start(&self, job: Uuid, start: &JobStart) -> Result<JobStatus> {
        let request = self.request(Method::PUT, &format!("jobs/{job}")).header(CONTENT_TYPE, JSON);
        let body = serde_json::to_vec(start)?.into();
        let reply = checked(self.call(request, body, REQUEST_LIMIT).await?).await?;
        Ok(serde_json::from_slice(&take(reply, LARGEST_ANSWER).await?)?)
    }

    pub async fn stop(&self, job: Uuid) -> Result {
        let request = self.request(Method::DELETE, &format!("jobs/{job}"));
        checked(self.call(request, Bytes::new(), HEALTH_LIMIT).await?).await?;
        Ok(())
    }

    pub async fn read(&self, job: Uuid, from: u64, wait: bool) -> Result<(JobStatus, Vec<u8>)> {
        let wait = if wait { LONGEST_WAIT_SECONDS } else { 0 };
        let request = self.request(Method::GET, &format!("jobs/{job}/output?from={from}&wait={wait}"));
        let reply = checked(self.call(request, Bytes::new(), REQUEST_LIMIT).await?).await?;

        let status = reply.headers().get(JOB_HEADER).and_then(|status| status.to_str().ok());
        let status = serde_json::from_str(status.unwrap_or_default())?;
        Ok((status, take(reply, LARGEST_READ_ANSWER).await?.into()))
    }
}

fn trusting(certificate: &str) -> Result<ClientConfig> {
    let unusable = |error: String| ComputerError::Computer(format!("its certificate can't be used: {error}"));
    let certificate = CertificateDer::from_pem_slice(certificate.as_bytes());
    let mut roots = RootCertStore::empty();
    roots
        .add(certificate.map_err(|error| unusable(error.to_string()))?)
        .map_err(|error| unusable(error.to_string()))?;

    let versions = ClientConfig::builder_with_provider(aws_lc_rs::default_provider().into())
        .with_safe_default_protocol_versions()
        .map_err(|error| unusable(error.to_string()))?;
    Ok(versions.with_root_certificates(roots).with_no_client_auth())
}

async fn take(reply: Response<Incoming>, limit: usize) -> Result<Bytes> {
    let mut body = reply.into_body();
    let mut content = Vec::new();

    while let Some(frame) = timeout(REQUEST_LIMIT, body.frame()).await.map_err(|_| too_slow())? {
        let Ok(part) = frame.map_err(broken)?.into_data() else { continue };
        if content.len() + part.len() > limit {
            return Err(ComputerError::Computer("the computer's answer is too long".to_owned()).into());
        }
        content.extend_from_slice(&part);
    }

    Ok(content.into())
}

async fn checked(reply: Response<Incoming>) -> Result<Response<Incoming>> {
    let status = reply.status();
    if status.is_success() {
        return Ok(reply);
    }

    let reason = take(reply, LARGEST_ANSWER).await.unwrap_or_default();
    let reason = String::from_utf8_lossy(&reason).into_owned();
    Err(ComputerError::Refused { status: status.as_u16(), reason }.into())
}

fn failed(error: CallError) -> ComputerError {
    let mut cause: Option<&(dyn StandardError + 'static)> = Some(&error);

    while let Some(error) = cause {
        match error.downcast_ref::<ComputerError>() {
            Some(ComputerError::AdapterUnreachable) => return ComputerError::AdapterUnreachable,
            Some(ComputerError::NotRunning) => return ComputerError::NotRunning,
            Some(ComputerError::Adapter(reason)) => return ComputerError::Adapter(reason.clone()),
            Some(_) | None => cause = error.source(),
        }
    }

    broken(error)
}

fn broken(error: impl StandardError) -> ComputerError {
    ComputerError::Unanswered(error.to_string())
}

fn too_slow() -> ComputerError {
    ComputerError::Unanswered("it took too long to answer".to_owned())
}
