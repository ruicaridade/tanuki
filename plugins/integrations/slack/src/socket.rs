use std::time::Duration;

use axum::http::Uri;
use futures::{SinkExt, StreamExt};
use hyper_rustls::MaybeHttpsStream;
use hyper_util::rt::TokioIo;
use tokio::net::TcpStream;
use tokio::time::{Instant, Interval, MissedTickBehavior, interval_at, timeout, timeout_at};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{Bytes, Error, Message};
use tokio_tungstenite::{WebSocketStream, client_async_with_config};

use crate::errors::SlackApiError;
use crate::wire::{Acknowledgement, SocketMessage};

const ANSWER_LIMIT: Duration = Duration::from_secs(10);
const LONGEST_SILENCE: Duration = Duration::from_secs(60);
const PING_EVERY: Duration = Duration::from_secs(20);
const LARGEST_MESSAGE: usize = 4 * 1024 * 1024;

type Stream = TokioIo<MaybeHttpsStream<TokioIo<TcpStream>>>;
type Received<T = ()> = Result<T, SlackApiError>;

pub struct Socket {
    stream: WebSocketStream<Stream>,
    pings: Interval,
    heard: Instant,
}

impl Socket {
    pub async fn open(address: Uri, stream: Stream) -> Received<Self> {
        let config = WebSocketConfig::default()
            .max_message_size(Some(LARGEST_MESSAGE))
            .max_frame_size(Some(LARGEST_MESSAGE));
        let opening = client_async_with_config(address, stream, Some(config));
        let (stream, _) = timeout(ANSWER_LIMIT, opening).await.map_err(|_| silent())?.map_err(lost)?;

        let mut pings = interval_at(Instant::now() + PING_EVERY, PING_EVERY);
        pings.set_missed_tick_behavior(MissedTickBehavior::Delay);
        Ok(Self { stream, pings, heard: Instant::now() })
    }

    pub async fn next(&mut self) -> Received<SocketMessage> {
        loop {
            let message = tokio::select! {
                message = timeout_at(self.heard + LONGEST_SILENCE, self.stream.next()) => {
                    message.map_err(|_| silent())?.ok_or_else(closed)?.map_err(lost)?
                }
                _ = self.pings.tick() => {
                    self.send(Message::Ping(Bytes::new())).await?;
                    continue;
                }
            };
            self.heard = Instant::now();

            match message {
                Message::Text(text) => {
                    return serde_json::from_str(&text)
                        .map_err(|_| SlackApiError::unavailable("Slack sent a message Tanuki can't read"));
                }
                Message::Close(_) => return Err(closed()),
                _ => {}
            }
        }
    }

    pub async fn acknowledge(&mut self, envelope_id: &str) -> Received {
        let answer = serde_json::to_string(&Acknowledgement { envelope_id })
            .map_err(|error| SlackApiError::unavailable(error.to_string()))?;
        self.send(Message::text(answer)).await
    }

    async fn send(&mut self, message: Message) -> Received {
        timeout(ANSWER_LIMIT, self.stream.send(message)).await.map_err(|_| silent())?.map_err(lost)
    }
}

fn silent() -> SlackApiError {
    SlackApiError::unavailable("Slack went silent")
}

fn closed() -> SlackApiError {
    SlackApiError::unavailable("Slack closed the connection")
}

fn lost(error: Error) -> SlackApiError {
    SlackApiError::unavailable(format!("the connection to Slack was lost: {error}"))
}

#[cfg(test)]
mod tests {
    use tokio::net::TcpListener;
    use tokio::time::pause;
    use tokio_tungstenite::accept_async;

    use super::*;

    #[tokio::test]
    async fn a_connection_that_falls_silent_is_noticed() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let stream = TcpStream::connect(address).await.unwrap();
        let (accepted, _) = listener.accept().await.unwrap();

        let stream = TokioIo::new(MaybeHttpsStream::Http(TokioIo::new(stream)));
        let opening = Socket::open(format!("ws://{address}/").parse().unwrap(), stream);
        let (silent, opened) = tokio::join!(accept_async(accepted), opening);
        let (_silent, mut socket) = (silent.unwrap(), opened.unwrap());

        pause();
        let began = Instant::now();
        let ended = socket.next().await.err().unwrap();
        assert_eq!(ended.to_string(), "Slack went silent");
        assert!(began.elapsed() <= LONGEST_SILENCE + PING_EVERY);
    }
}
