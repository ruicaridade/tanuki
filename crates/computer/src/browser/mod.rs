mod keyboard;
mod launch;
mod pipe;
mod session;
mod view;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tanuki_protocol::{BrowserAction, BrowserPage};
use thiserror::Error;
use tokio::sync::Mutex as Turn;
use tokio::time::timeout;
use uuid::Uuid;

use crate::error::{ComputerError, Result};
use session::Session;

pub use view::view;

const CLOSING_LIMIT: Duration = Duration::from_secs(4);

#[derive(Debug, Error)]
pub enum BrowserError {
    #[error("the browser couldn't start: {0}")]
    Start(#[from] std::io::Error),
    #[error("the browser stopped")]
    Closed,
    #[error("the page didn't answer in time")]
    Silent,
    #[error("the browser refused: {0}")]
    Refused(String),
    #[error("{0}")]
    Page(String),
}

pub struct Browser {
    program: PathBuf,
    home: PathBuf,
    running: Turn<Option<Arc<Session>>>,
    turn: Turn<()>,
    holder: Mutex<Option<Uuid>>,
}

impl Browser {
    pub fn new(program: PathBuf, home: PathBuf) -> Self {
        Self { program, home, running: Turn::default(), turn: Turn::default(), holder: Mutex::default() }
    }

    pub async fn act(&self, action: BrowserAction) -> Result<BrowserPage> {
        let _turn = self.turn.lock().await;
        if self.holder().is_some() {
            return Err(ComputerError::Held);
        }

        Ok(self.session().await?.act(action).await?)
    }

    async fn session(&self) -> Result<Arc<Session>, BrowserError> {
        let mut running = self.running.lock().await;

        if let Some(session) = running.as_ref().filter(|session| !session.ended.is_cancelled()) {
            return Ok(session.clone());
        }

        let session = Session::start(&self.program, &self.home).await?;
        *running = Some(session.clone());
        Ok(session)
    }

    async fn hold(&self, viewer: Uuid) {
        *self.holder() = Some(viewer);
        drop(self.turn.lock().await);
    }

    fn is_held_by(&self, viewer: Uuid) -> bool {
        *self.holder() == Some(viewer)
    }

    fn release(&self, viewer: Uuid) -> bool {
        self.holder().take_if(|holder| *holder == viewer).is_some()
    }

    fn holder(&self) -> MutexGuard<'_, Option<Uuid>> {
        self.holder.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub async fn stop(&self) {
        if let Some(session) = self.running.lock().await.take() {
            timeout(CLOSING_LIMIT, session.close()).await.ok();
        }
    }
}
