mod keyboard;
mod launch;
mod pipe;
mod session;
mod view;

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tanuki_protocol::{BrowserAction, BrowserPage};
use thiserror::Error;
use tokio::sync::Mutex as Turn;
use tokio::time::{sleep, timeout};
use tracing::info;
use uuid::Uuid;

use crate::error::{ComputerError, Result};
use session::Session;

pub use view::view;

const CLOSING_LIMIT: Duration = Duration::from_secs(4);
const SHORTEST_IDLE: Duration = Duration::from_secs(1);
const CHECKS_PER_IDLE: u32 = 8;
const REOPENED: &str = "Your browser had closed, so this step wasn't done. It opened \
                        its last page again. Read the page before you go on";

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
    idle: Duration,
    viewers: AtomicUsize,
    running: Turn<Option<Arc<Session>>>,
    turn: Turn<()>,
    holder: Mutex<Option<Uuid>>,
}

impl Browser {
    pub fn new(program: PathBuf, home: PathBuf, idle: Duration) -> Self {
        Self {
            program,
            home,
            idle: idle.max(SHORTEST_IDLE),
            viewers: AtomicUsize::new(0),
            running: Turn::default(),
            turn: Turn::default(),
            holder: Mutex::default(),
        }
    }

    pub async fn act(&self, action: BrowserAction) -> Result<BrowserPage> {
        let _turn = self.turn.lock().await;
        if self.holder().is_some() {
            return Err(ComputerError::Held);
        }

        let (session, opened) = self.session(&mut *self.running.lock().await).await?;
        if opened && action.needs_same_page() {
            return Err(BrowserError::Page(REOPENED.to_owned()).into());
        }

        let answer = session.act(action).await;
        session.touch();
        Ok(answer?)
    }

    async fn session(
        &self,
        running: &mut Option<Arc<Session>>,
    ) -> Result<(Arc<Session>, bool), BrowserError> {
        if let Some(session) = running.as_ref().filter(|session| !session.ended.is_cancelled()) {
            return Ok((session.clone(), false));
        }

        let session = Session::start(&self.program, &self.home).await?;
        *running = Some(session.clone());
        Ok((session, true))
    }

    async fn watch(self: &Arc<Self>) -> Result<Watched, BrowserError> {
        let mut running = self.running.lock().await;
        let (session, _) = self.session(&mut running).await?;

        self.viewers.fetch_add(1, Ordering::SeqCst);
        Ok(Watched { browser: self.clone(), session })
    }

    pub async fn close_unused(&self) {
        loop {
            sleep(self.idle / CHECKS_PER_IDLE).await;

            let Ok(_turn) = self.turn.try_lock() else { continue };
            let mut running = self.running.lock().await;
            let watched = self.viewers.load(Ordering::SeqCst) > 0;

            if let Some(session) = running.take_if(|session| !watched && session.quiet() >= self.idle) {
                info!("nobody uses the browser");
                timeout(CLOSING_LIMIT, session.close()).await.ok();
                session.ended.cancel();
            }
        }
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

struct Watched {
    browser: Arc<Browser>,
    session: Arc<Session>,
}

impl Drop for Watched {
    fn drop(&mut self) {
        self.session.touch();
        self.browser.viewers.fetch_sub(1, Ordering::SeqCst);
    }
}
