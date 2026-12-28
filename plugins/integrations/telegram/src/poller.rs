use std::convert::Infallible;
use std::sync::Arc;
use std::time::Duration;

use sqlx::PgPool;
use tanuki_plugin::Listener;
use tanuki_plugin::protocol::ConnectionVersion;
use tokio::sync::watch;
use tokio::time::{Instant, sleep};
use tracing::warn;

use crate::api::TelegramApi;
use crate::connector::{Connected, Connector};
use crate::errors::{Result, TelegramError};
use crate::intake::Intake;
use crate::wire::Update;

#[derive(Clone, Copy)]
pub struct Pace {
    pub poll: Duration,
    pub undisturbed: Duration,
    pub shortest_wait: Duration,
    pub longest_wait: Duration,
    pub list_again: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            poll: Duration::from_secs(50),
            undisturbed: Duration::from_secs(45),
            shortest_wait: Duration::from_secs(1),
            longest_wait: Duration::from_secs(60),
            list_again: Duration::from_secs(3 * 60),
        }
    }
}

pub struct Poller {
    listener: Listener,
    db: PgPool,
    api: Arc<TelegramApi>,
    binding: ConnectionVersion,
    pace: Pace,
    try_again: watch::Receiver<()>,
    failures: u32,
    conflicts: u32,
    polling_since: Instant,
}

impl Poller {
    pub fn new(
        listener: Listener,
        db: PgPool,
        api: Arc<TelegramApi>,
        binding: ConnectionVersion,
        pace: Pace,
        try_again: watch::Receiver<()>,
    ) -> Self {
        let polling_since = Instant::now();
        Self { listener, db, api, binding, pace, try_again, failures: 0, conflicts: 0, polling_since }
    }

    pub async fn run(mut self) {
        loop {
            let Err(error) = self.poll().await;
            let bot_id = self.binding.bot_id;
            let wait = self.wait_after(&error);
            self.failures += 1;
            warn!(%bot_id, %error, seconds = wait.as_secs(), "telegram can't be polled, so Tanuki tries again");

            if wait >= self.pace.longest_wait
                && let Err(error) = self.connector().report(&self.binding, &error).await
            {
                warn!(%bot_id, %error, "a telegram bot's problem wasn't saved");
            }

            self.pause(&error, wait).await;
        }
    }

    async fn poll(&mut self) -> Result<Infallible> {
        let mut connected = self.connector().connect(&self.binding).await?;
        let mut offset = None;
        let mut wait = Duration::ZERO;
        self.polling_since = Instant::now();

        loop {
            let updates = match self.api.get_updates(&connected.token, offset, wait).await {
                Err(TelegramError::Conflict) => {
                    self.end_conflict(&connected).await?;
                    continue;
                }
                updates => updates?,
            };

            offset = self.take(&connected, updates).await?;
            self.settle(&mut connected).await?;
            wait = self.pace.poll;
        }
    }

    async fn end_conflict(&mut self, connected: &Connected) -> Result {
        self.api.delete_webhook(&connected.token).await?;
        self.polling_since = Instant::now();
        self.conflicts += 1;

        if self.conflicts > 1 { Err(TelegramError::Conflict) } else { Ok(()) }
    }

    async fn take(&self, connected: &Connected, updates: Vec<Update>) -> Result<Option<i64>> {
        let Some(last) = updates.iter().map(|update| update.update_id).max() else {
            return Ok(None);
        };

        let bot_id = self.binding.bot_id;
        let me = connected.me.clone();
        let intake = Intake { db: self.db.clone(), core: self.listener.core(), bot_id, me };
        let mut events = Vec::new();

        for update in updates {
            let update_id = update.update_id;

            match intake.read(update).await {
                Err(TelegramError::Json(error)) => {
                    warn!(%bot_id, update_id, %error, "skipped a telegram update that can't be read");
                }
                event => events.extend(event?),
            }
        }

        self.listener.deliver_or_skip(events).await?;
        Ok(Some(last + 1))
    }

    async fn settle(&mut self, connected: &mut Connected) -> Result {
        if self.conflicts > 0 && self.polling_since.elapsed() < self.pace.undisturbed {
            return Ok(());
        }

        self.connector().clear_problem(connected).await?;
        (self.failures, self.conflicts) = (0, 0);
        Ok(())
    }

    fn wait_after(&self, error: &TelegramError) -> Duration {
        if error.needs_a_person() {
            return self.pace.longest_wait;
        }

        let wait = self.pace.shortest_wait.saturating_mul(2_u32.saturating_pow(self.failures));
        wait.min(self.pace.longest_wait).max(error.retry_after().unwrap_or_default())
    }

    async fn pause(&mut self, error: &TelegramError, wait: Duration) {
        if error.retry_after().is_some() {
            return sleep(wait).await;
        }

        tokio::select! {
            () = sleep(wait) => {}
            Ok(()) = self.try_again.changed() => {}
        }
    }

    fn connector(&self) -> Connector {
        Connector { db: self.db.clone(), api: self.api.clone(), core: self.listener.core() }
    }
}
