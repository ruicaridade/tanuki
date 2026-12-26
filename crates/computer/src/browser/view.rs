use std::sync::Arc;
use std::time::Duration;

use axum::extract::ws::{Message, WebSocket};
use bytes::Bytes;
use futures::stream::{SplitSink, SplitStream};
use futures::{SinkExt, StreamExt};
use tanuki_protocol::{BrowserInput, BrowserState};
use tokio::sync::watch;
use tokio::time::timeout;
use tracing::warn;
use uuid::Uuid;

use crate::browser::session::Session;
use crate::browser::{Browser, BrowserError};

const SEND_LIMIT: Duration = Duration::from_secs(10);

pub async fn view(browser: Arc<Browser>, socket: WebSocket) {
    let watched = match browser.watch().await {
        Ok(watched) => watched,
        Err(error) => return warn!(%error, "nobody can watch the browser"),
    };
    let session = &watched.session;
    let viewer = Uuid::new_v4();
    let (sender, receiver) = socket.split();
    let (state, frames) = session.watch();

    if let Err(error) = session.cast().await {
        warn!(%error, "the browser's picture couldn't be sent");
    }

    tokio::select! {
        () = show(sender, state, frames) => {}
        _ = obey(&browser, session, viewer, receiver) => {}
        () = session.ended.cancelled() => {}
    }

    if browser.release(viewer) {
        session.resize(None).await.ok();
    }
    session.cast().await.ok();
}

async fn show(
    mut sender: SplitSink<WebSocket, Message>,
    mut state: watch::Receiver<BrowserState>,
    mut frames: watch::Receiver<Option<Bytes>>,
) {
    loop {
        let message = tokio::select! {
            biased;
            Ok(()) = state.changed() => {
                let state = state.borrow_and_update().clone();
                serde_json::to_string(&state).ok().map(|state| Message::Text(state.into()))
            }
            Ok(()) = frames.changed() => frames.borrow_and_update().clone().map(Message::Binary),
            else => return,
        };

        if let Some(message) = message
            && !matches!(timeout(SEND_LIMIT, sender.send(message)).await, Ok(Ok(())))
        {
            return;
        }
    }
}

async fn obey(
    browser: &Browser,
    session: &Session,
    viewer: Uuid,
    mut receiver: SplitStream<WebSocket>,
) -> Result<(), BrowserError> {
    while let Some(Ok(message)) = receiver.next().await {
        let Message::Text(text) = message else { continue };
        let Ok(input) = serde_json::from_str::<BrowserInput>(&text) else { continue };

        match input {
            _ if !input.is_sound() => {}
            BrowserInput::Take { width, height } => {
                browser.hold(viewer).await;
                session.resize(Some((width, height))).await?;
            }
            BrowserInput::Return {} => {
                if browser.release(viewer) {
                    session.resize(None).await?;
                }
            }
            input if browser.is_held_by(viewer) => session.input(input).await?,
            _ => {}
        }
    }

    Ok(())
}
