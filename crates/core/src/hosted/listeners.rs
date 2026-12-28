use std::panic::AssertUnwindSafe;
use std::time::Duration;

use futures::FutureExt;
use reqwest::Response;
use sqlx::Error as DatabaseError;
use tanuki::prelude::*;
use tanuki::protocol::{
    BatchConfirmation, LARGEST_BATCH, LARGEST_BATCH_BYTES, LISTENER_SIGN_SECONDS, LISTENER_SILENCE_SECONDS,
    ListenRequest, ListenerMessage, ListenerRenewal, PluginEvent, PluginFailure,
};
use tanuki::schema::JsonObject;
use tanuki::scope::Container;
use tanuki::tracing::{info, warn};
use tokio::sync::watch;
use tokio::task::JoinSet;
use tokio::time::{Instant, MissedTickBehavior, interval_at, sleep, timeout, timeout_at};

use crate::hosted::access::Grant;
use crate::hosted::events::EventRefused;
use crate::hosted::host::{PluginRefusal, QUESTION_LIMIT};
use crate::hosted::plugin::HostedPlugin;
use crate::queries::listener as queries;

const SIGN_EVERY: Duration = Duration::from_secs(LISTENER_SIGN_SECONDS);
const LONGEST_SILENCE: Duration = Duration::from_secs(LISTENER_SILENCE_SECONDS);
const STORE_LIMIT: Duration = Duration::from_secs(15);
const TELL_LIMIT: Duration = Duration::from_secs(5);
const HELD_ELSEWHERE_WAIT: Duration = Duration::from_secs(5);
const STOP_LIMIT: Duration = Duration::from_secs(25);
const SHORTEST_WAIT: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_secs(60);
const LONGEST_ERROR: usize = 1000;
const NEWLINE: u8 = b'\n';
const DATA_EXCEPTION: &str = "22";
const PROGRAM_LIMIT_EXCEEDED: &str = "54000";

#[derive(Debug, thiserror::Error, Failure)]
enum ListenerError {
    #[error("{plugin} stopped listening")]
    #[failure(name = "PluginListenerEndedError")]
    Ended { plugin: &'static str },
    #[error("{plugin} gave no sign of life while it listened")]
    #[failure(name = "PluginListenerSilentError")]
    Silent { plugin: &'static str },
    #[error("another Tanuki took over listening to {plugin}")]
    #[failure(name = "PluginListenerReplacedError")]
    Replaced { plugin: &'static str },
    #[error("the database took too long to answer")]
    #[failure(name = "PluginListenerStorageError")]
    Slow,
    #[error("listening to {plugin} panicked")]
    #[failure(name = "PluginListenerPanicError")]
    Panicked { plugin: &'static str },
}

pub struct Listeners {
    stop: watch::Sender<bool>,
    running: JoinSet<()>,
}

impl Listeners {
    pub fn start(context: &Context) -> Self {
        let (stop, stopped) = watch::channel(false);
        let mut running = JoinSet::new();
        let hosted = context.registry.plugins().iter().filter_map(HostedPlugin::of);

        for plugin in hosted.filter(|plugin| plugin.definition.manifest.listens) {
            let listener = PluginListener {
                plugin: plugin.clone(),
                container: context.container.clone(),
                listener_id: Uuid::nil(),
                stop: Stop(stopped.clone()),
            };
            running.spawn(listener.run());
        }

        Self { stop, running }
    }

    pub async fn stop(mut self) {
        self.stop.send_replace(true);
        let ending = async { while self.running.join_next().await.is_some() {} };

        if timeout(STOP_LIMIT, ending).await.is_err() {
            warn!("stopping while a plugin still listens");
        }
    }
}

#[derive(Clone)]
struct Stop(watch::Receiver<bool>);

impl Stop {
    fn is_requested(&self) -> bool {
        *self.0.borrow()
    }

    async fn requested(&self) {
        let _ = self.0.clone().wait_for(|stopped| *stopped).await;
    }
}

struct PluginListener {
    plugin: HostedPlugin,
    container: Arc<Container>,
    listener_id: Uuid,
    stop: Stop,
}

impl PluginListener {
    async fn run(mut self) {
        let plugin = self.plugin.label();
        let mut wait = SHORTEST_WAIT;

        while !self.stop.is_requested() {
            self.listener_id = Uuid::now_v7();
            let began = Instant::now();

            if let Err(error) = self.caught(self.listen()).await {
                warn!(plugin, ?error, "a plugin can't listen, so Tanuki tries again");

                if began.elapsed() > LONGEST_WAIT {
                    wait = SHORTEST_WAIT;
                }

                self.pause(wait).await;
                wait = (wait * 2).min(LONGEST_WAIT);
            }
        }
    }

    async fn caught(&self, work: impl Future<Output = Result>) -> Result {
        let panicked = |_| Err(ListenerError::Panicked { plugin: self.plugin.label() }.into());
        AssertUnwindSafe(work).catch_unwind().await.unwrap_or_else(panicked)
    }

    async fn pause(&self, wait: Duration) {
        tokio::select! {
            () = sleep(wait) => {}
            () = self.stop.requested() => {}
        }
    }

    async fn listen(&self) -> Result {
        if !within(STORE_LIMIT, self.take_hold()).await? {
            self.pause(HELD_ELSEWHERE_WAIT).await;
            return Ok(());
        }

        let listened = self.caught(self.hold()).await;
        let released = within(STORE_LIMIT, self.release(listened.as_ref().err())).await;
        listened.and(released)
    }

    async fn hold(&self) -> Result {
        let opened = tokio::select! {
            opened = self.open() => opened?,
            error = self.keep_hold() => return Err(error),
            () = self.stop.requested() => return Ok(()),
        };

        let plugin = self.plugin.label();
        let mut messages = Messages { plugin: &self.plugin, response: opened, received: Vec::new() };
        let mut signs = interval_at(Instant::now() + SIGN_EVERY, SIGN_EVERY);
        signs.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut heard = Instant::now();
        let mut connected = false;

        loop {
            let message = tokio::select! {
                () = self.stop.requested() => return Ok(()),
                _ = signs.tick() => {
                    self.renew().await?;
                    continue;
                }
                message = timeout_at(heard + LONGEST_SILENCE, messages.next()) => {
                    message.map_err(|_| ListenerError::Silent { plugin })??
                }
            };

            if let ListenerMessage::Failed { failure } = message {
                return Err(PluginRefusal(failure).into());
            }

            if !connected {
                within(STORE_LIMIT, self.mark_connected()).await?;
                info!(plugin, "a plugin listens");
                connected = true;
            }

            if let ListenerMessage::Batch { id, events } = message {
                self.take(id, events).await?;
            }

            heard = Instant::now();
        }
    }

    async fn open(&self) -> Result<Response> {
        let core = self.plugin.program.core(QUESTION_LIMIT, Grant::default())?;
        let request = ListenRequest { listener_id: self.listener_id, core };
        self.plugin.program.open("listen", &request, QUESTION_LIMIT).await
    }

    async fn keep_hold(&self) -> Error {
        loop {
            sleep(SIGN_EVERY).await;

            if let Err(error) = within(STORE_LIMIT, self.extend_hold()).await {
                return error;
            }
        }
    }

    async fn renew(&self) -> Result {
        within(STORE_LIMIT, self.extend_hold()).await?;
        let core = self.plugin.program.core(QUESTION_LIMIT, Grant::default())?;
        let renewal = ListenerRenewal { listener_id: self.listener_id, core };
        self.plugin.program.require("listen/renew", &renewal, TELL_LIMIT).await.map(drop::<JsonObject>)
    }

    async fn take(&self, batch_id: u64, events: Vec<PluginEvent>) -> Result {
        let refused = match within(STORE_LIMIT, self.store(events)).await {
            Ok(()) => None,
            Err(error) if error.permanent() || is_unstorable(&error) => {
                warn!(plugin = self.plugin.label(), ?error, "refused a batch of events");
                Some(PluginFailure { message: describe(&error), permanent: true, unwritten: true })
            }
            Err(error) => return Err(error),
        };

        if let Some(refused) = &refused {
            let error = PluginRefusal(refused.clone()).into();
            within(STORE_LIMIT, self.record_error(&error)).await?;
        }

        let confirmation = BatchConfirmation { listener_id: self.listener_id, batch_id, refused };
        let told = self.plugin.program.require("listen/confirm", &confirmation, TELL_LIMIT).await;
        told.map(drop::<JsonObject>)
    }

    async fn store(&self, events: Vec<PluginEvent>) -> Result {
        if events.len() > LARGEST_BATCH {
            let reason = format!("a batch holds at most {LARGEST_BATCH} events");
            return Err(EventRefused::new(self.plugin.label(), reason).into());
        }

        if let Some(event) = events.iter().find(|event| !is_keyed(event)) {
            let reason = format!("a listener's event needs a key that starts with {}:", event.event_type);
            return Err(EventRefused::new(&event.event_type, reason).into());
        }

        let scope = self.scope();
        self.require_hold(scope.db()).await?;

        for event in self.plugin.take_in(&scope, events).await? {
            scope.events().emit(event).await?;
        }

        scope.db().commit().await
    }

    fn scope(&self) -> Scope {
        Scope::open(self.container.clone(), None)
    }

    async fn take_hold(&self) -> Result<bool> {
        let (scope, seconds) = (self.scope(), LONGEST_SILENCE.as_secs_f64());
        let label = self.plugin.label();
        let held = queries::create_listener(scope.db(), label, self.listener_id, seconds).await?;
        scope.db().commit().await?;
        Ok(held)
    }

    async fn require_hold(&self, db: &Db) -> Result {
        let (plugin, seconds) = (self.plugin.label(), LONGEST_SILENCE.as_secs_f64());

        if !queries::update_listener_hold(db, plugin, self.listener_id, seconds).await? {
            return Err(ListenerError::Replaced { plugin }.into());
        }

        Ok(())
    }

    async fn extend_hold(&self) -> Result {
        let scope = self.scope();
        self.require_hold(scope.db()).await?;
        scope.db().commit().await
    }

    async fn mark_connected(&self) -> Result {
        let scope = self.scope();
        queries::update_listener_connected(scope.db(), self.plugin.label(), self.listener_id).await?;
        scope.db().commit().await
    }

    async fn record_error(&self, error: &Error) -> Result {
        let scope = self.scope();
        let (label, error) = (self.plugin.label(), describe(error));
        queries::update_listener_error(scope.db(), label, self.listener_id, &error).await?;
        scope.db().commit().await
    }

    async fn release(&self, error: Option<&Error>) -> Result {
        let (scope, label) = (self.scope(), self.plugin.label());

        if let Some(error) = error {
            queries::update_listener_error(scope.db(), label, self.listener_id, &describe(error)).await?;
        }

        queries::delete_listener_hold(scope.db(), label, self.listener_id).await?;
        scope.db().commit().await
    }
}

struct Messages<'a> {
    plugin: &'a HostedPlugin,
    response: Response,
    received: Vec<u8>,
}

impl Messages<'_> {
    async fn next(&mut self) -> Result<ListenerMessage> {
        loop {
            if let Some(end) = self.received.iter().position(|byte| *byte == NEWLINE) {
                let line: Vec<u8> = self.received.drain(..=end).collect();
                return Ok(serde_json::from_slice(&line).map_err(|_| self.plugin.program.unreadable())?);
            }

            if self.received.len() > LARGEST_BATCH_BYTES {
                return Err(self.plugin.program.unreadable().into());
            }

            let ended = || ListenerError::Ended { plugin: self.plugin.label() };
            let part = self.response.chunk().await.ok().flatten().ok_or_else(ended)?;
            self.received.extend_from_slice(&part);
        }
    }
}

async fn within<T>(limit: Duration, work: impl Future<Output = Result<T>>) -> Result<T> {
    timeout(limit, work).await.map_err(|_| ListenerError::Slow)?
}

fn is_keyed(event: &PluginEvent) -> bool {
    let key = event.key.as_deref().and_then(|key| key.strip_prefix(&event.event_type));
    key.and_then(|key| key.strip_prefix(':')).is_some_and(|own| !own.is_empty())
}

fn is_unstorable(error: &Error) -> bool {
    match error.find::<DatabaseError>() {
        Some(DatabaseError::Encode(_)) => true,
        Some(DatabaseError::Database(problem)) => problem
            .code()
            .is_some_and(|code| code.starts_with(DATA_EXCEPTION) || code == PROGRAM_LIMIT_EXCEEDED),
        _ => false,
    }
}

fn describe(error: &Error) -> String {
    if error.internal() {
        return "Tanuki couldn't store what the plugin received".to_owned();
    }

    error.to_string().chars().take(LONGEST_ERROR).collect()
}
