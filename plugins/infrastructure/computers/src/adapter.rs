use std::io;
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use futures::{SinkExt, StreamExt, TryStreamExt, future};
use reqwest::header::{CONNECTION, SEC_WEBSOCKET_ACCEPT, SEC_WEBSOCKET_KEY, SEC_WEBSOCKET_VERSION, UPGRADE};
use reqwest::redirect::Policy;
use reqwest::{Certificate, Client, RequestBuilder, Response, StatusCode};
use tanuki::Result;
use tanuki::protocol::{
    ADAPTER_VERSION, AdapterOffer, AdapterProblem, AdapterRefusal, LARGEST_ADAPTER_MESSAGE,
    LARGEST_PASSED_MESSAGE, MachineName, MachineStart, MachineState, OfferRead,
};
use tanuki::tracing::warn;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::time::timeout;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::client::generate_key;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};

use tokio_util::io::{CopyToBytes, SinkWriter, StreamReader};

use crate::errors::ComputerError;
use crate::settings::ComputersSettings;

const CONNECT_LIMIT: Duration = Duration::from_secs(5);
const ANSWER_LIMIT: Duration = Duration::from_secs(15);
const WORK_LIMIT: Duration = Duration::from_secs(120);

pub trait ByteStream: AsyncRead + AsyncWrite + Send {}

impl<Stream: AsyncRead + AsyncWrite + Send> ByteStream for Stream {}

pub type Passage = Pin<Box<dyn ByteStream>>;

pub struct Adapter {
    client: Client,
    connecting: Client,
    base: String,
    token: String,
    browser: bool,
}

impl Adapter {
    pub fn new(settings: &ComputersSettings) -> Result<Arc<Self>> {
        let certificate = settings.trusted_certificate();
        let extra = certificate.map(|text| Certificate::from_pem(text.as_bytes())).transpose();
        let extra = extra.map_err(ComputerError::Client)?;

        let builder = || {
            let builder = Client::builder()
                .no_proxy()
                .redirect(Policy::none())
                .connect_timeout(CONNECT_LIMIT)
                .tcp_keepalive(ANSWER_LIMIT);
            extra.iter().fold(builder, |builder, one| builder.tls_certs_only([one.clone()]))
        };

        Ok(Arc::new(Self {
            client: builder().timeout(WORK_LIMIT).build().map_err(ComputerError::Client)?,
            connecting: builder()
                .http1_only()
                .pool_max_idle_per_host(0)
                .build()
                .map_err(ComputerError::Client)?,
            base: format!("{}/{ADAPTER_VERSION}", settings.adapter_url.as_str().trim_end_matches('/')),
            token: settings.adapter_token().to_owned(),
            browser: settings.browser,
        }))
    }

    fn machine(&self, name: &MachineName) -> String {
        format!("{}/machines/{name}", self.base)
    }

    pub async fn offer(&self) -> Result<AdapterOffer> {
        let wanted = OfferRead { browser: self.browser };
        let request = self.client.get(format!("{}/offer", self.base)).query(&wanted).timeout(ANSWER_LIMIT);
        Ok(serde_json::from_slice(&self.ask(request).await?)?)
    }

    pub async fn start(&self, name: &MachineName, machine: &MachineStart) -> Result {
        self.ask(self.client.put(self.machine(name)).json(machine)).await?;
        Ok(())
    }

    pub async fn state(&self, name: &MachineName) -> Result<MachineState> {
        let request = self.client.get(self.machine(name)).timeout(ANSWER_LIMIT);
        Ok(serde_json::from_slice(&self.ask(request).await?)?)
    }

    pub async fn stop(&self, name: &MachineName) -> Result {
        self.ask(self.client.delete(self.machine(name))).await?;
        Ok(())
    }

    pub async fn erase(&self, name: &MachineName) -> Result {
        self.ask(self.client.delete(format!("{}/disk", self.machine(name)))).await?;
        Ok(())
    }

    async fn ask(&self, request: RequestBuilder) -> Result<Bytes> {
        let reply = request.bearer_auth(&self.token).send().await.map_err(unreachable)?;
        let status = reply.status();
        let body = take(reply).await?;

        if status.is_success() { Ok(body) } else { Err(refused(status, &body).into()) }
    }

    pub async fn connect(&self, name: &MachineName) -> Result<Passage, ComputerError> {
        let key = generate_key();
        let request = self
            .connecting
            .get(format!("{}/connection", self.machine(name)))
            .bearer_auth(&self.token)
            .header(CONNECTION, "upgrade")
            .header(UPGRADE, "websocket")
            .header(SEC_WEBSOCKET_VERSION, "13")
            .header(SEC_WEBSOCKET_KEY, &key);
        let reply = timeout(ANSWER_LIMIT, request.send()).await;
        let reply = reply.map_err(|_| ComputerError::AdapterUnreachable)?.map_err(unreachable)?;

        let status = reply.status();
        if status != StatusCode::SWITCHING_PROTOCOLS {
            return Err(refused(status, &take(reply).await?));
        }

        let accepted = reply.headers().get(SEC_WEBSOCKET_ACCEPT).map(|accepted| accepted.as_bytes());
        if accepted != Some(derive_accept_key(key.as_bytes()).as_bytes()) {
            return Err(ComputerError::Adapter("it didn't accept the connection".to_owned()));
        }

        let limits = WebSocketConfig::default()
            .max_message_size(Some(LARGEST_PASSED_MESSAGE))
            .max_frame_size(Some(LARGEST_PASSED_MESSAGE))
            .write_buffer_size(0);
        let upgraded = reply.upgrade().await.map_err(unreachable)?;
        let socket = WebSocketStream::from_raw_socket(upgraded, Role::Client, Some(limits)).await;
        Ok(as_bytes(socket))
    }
}

fn as_bytes<Stream>(socket: WebSocketStream<Stream>) -> Passage
where
    Stream: AsyncRead + AsyncWrite + Send + Unpin + 'static,
{
    let (sending, receiving) = socket.split();
    let received = receiving.map_err(io::Error::other).try_filter_map(|message| {
        future::ready(match message {
            Message::Binary(piece) => Ok(Some(piece)),
            Message::Text(_) => Err(io::ErrorKind::InvalidData.into()),
            _ => Ok(None),
        })
    });
    let sending = sending
        .sink_map_err(io::Error::other)
        .with(|piece: Bytes| future::ready(Ok::<_, io::Error>(Message::Binary(piece))));

    let reader = StreamReader::new(received);
    let writer = SinkWriter::new(CopyToBytes::new(sending));
    Box::pin(tokio::io::join(reader, writer))
}

async fn take(mut reply: Response) -> Result<Bytes, ComputerError> {
    let mut content = Vec::new();

    while let Some(part) = reply.chunk().await.map_err(unreachable)? {
        if content.len() + part.len() > LARGEST_ADAPTER_MESSAGE {
            return Err(ComputerError::Adapter("its answer is too long".to_owned()));
        }
        content.extend_from_slice(&part);
    }

    Ok(content.into())
}

fn refused(status: StatusCode, body: &[u8]) -> ComputerError {
    let Ok(refusal) = serde_json::from_slice::<AdapterRefusal>(body) else {
        warn!(%status, "what runs the computers gave an answer that can't be read");
        return ComputerError::AdapterUnreachable;
    };

    match refusal.problem {
        AdapterProblem::NotRunning => ComputerError::NotRunning,
        AdapterProblem::Unauthorized
        | AdapterProblem::WrongVersion
        | AdapterProblem::Invalid
        | AdapterProblem::NotOffered
        | AdapterProblem::TooMany
        | AdapterProblem::Failed => ComputerError::Adapter(refusal.reason),
    }
}

fn unreachable(error: reqwest::Error) -> ComputerError {
    warn!(error = ?error.without_url(), "what runs the computers can't be reached");
    ComputerError::AdapterUnreachable
}
