use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Duration;

use backon::{ExponentialBuilder, Retryable};
use chrono::Utc;
use slack_morphism::{SlackApiToken, SlackApiTokenValue};
use sqlx::PgPool;
use tanuki_plugin::protocol::PluginEvent;
use tanuki_plugin::{Listener, Result as Listened};
use tokio::sync::oneshot;
use tokio::task::{AbortHandle, JoinSet};
use tokio::time::{Instant, sleep, sleep_until, timeout};
use tracing::{error, info, warn};
use uuid::Uuid;

use crate::api::SlackApi;
use crate::desk::Signals;
use crate::errors::{Failure, Result, SlackApiError, SlackError};
use crate::events::{Event, SlackDisconnectionNoticeRequested};
use crate::intake::Intake;
use crate::models::{DisconnectedApp, ListeningApp};
use crate::queries;
use crate::socket::Socket;
use crate::wire::{Callback, DebugInfo, Payload, SocketMessage};

const LIST_EVERY: Duration = Duration::from_secs(60);
const LOOK_EVERY: Duration = Duration::from_secs(30);
const SHORTEST_WAIT: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_secs(60);
const HELLO_LIMIT: Duration = Duration::from_secs(30);
const REPLACE_BEFORE_END: Duration = Duration::from_secs(60);
const DRAIN_LIMIT: Duration = Duration::from_secs(5 * 60);
const STORE_ATTEMPTS: usize = 5;
const REPORT_AFTER: Duration = Duration::from_secs(5 * 60);
const CHECK_LIMIT: Duration = Duration::from_secs(5);
const BATCH: i64 = 50;
const APP_TOKEN: &str = "app token";
const SOCKET_MODE_OFF: &str = "link_disabled";

struct Held {
    app: ListeningApp,
    connection: AbortHandle,
}

enum Leaving {
    Refreshed,
    Lost(Problem),
}

struct Problem {
    reason: String,
    needs_person: bool,
}

impl Problem {
    fn passing(reason: impl Into<String>) -> Self {
        Self { reason: reason.into(), needs_person: false }
    }
}

impl From<Failure> for Problem {
    fn from(error: Failure) -> Self {
        Self { reason: error.explain(APP_TOKEN), needs_person: error.needs_person() }
    }
}

#[derive(Clone)]
pub struct Reception {
    pub api: Arc<SlackApi>,
    pub db: PgPool,
    pub signals: Arc<Signals>,
    pub listener: Listener,
}

impl Reception {
    pub async fn run(self) -> Listened {
        queries::update_apps_disconnected(&self.db).await.map_err(|error| error.unwritten())?;

        tokio::select! {
            () = self.hold_apps() => {}
            () = self.deliver_received() => {}
        }

        Ok(())
    }

    async fn hold_apps(&self) {
        let mut connections = JoinSet::new();
        let mut held: HashMap<Uuid, Held> = HashMap::new();

        loop {
            while connections.try_join_next().is_some() {}

            match queries::list_listening_apps(&self.db).await {
                Ok(apps) => {
                    held.retain(|_, known| {
                        let keep = apps.contains(&known.app) && !known.connection.is_finished();

                        if !keep {
                            known.connection.abort();
                        }

                        keep
                    });

                    for app in apps {
                        held.entry(app.id).or_insert_with(|| {
                            let connection = connections.spawn(self.clone().hold(app.clone()));
                            Held { app, connection }
                        });
                    }
                }
                Err(error) => warn!(%error, "the slack apps can't be listed"),
            }

            if let Err(error) = self.report_disconnected().await {
                warn!(%error, "the slack apps that can't connect can't be reported");
            }

            tokio::select! {
                () = self.signals.apps.notified() => {}
                () = sleep(LIST_EVERY) => {}
            }
        }
    }

    async fn report_disconnected(&self) -> Result {
        let some_time_ago = Utc::now() - REPORT_AFTER;
        queries::update_apps_recovered(&self.db, some_time_ago).await?;
        queries::update_apps_missing_token(&self.db).await?;
        let mut told_together: BTreeMap<_, Vec<_>> = BTreeMap::new();

        for app in queries::list_disconnected_apps(&self.db, some_time_ago).await? {
            let audience = (app.team_id.clone(), app.responsible_user_id.clone());
            told_together.entry(audience).or_default().push(app);
        }

        for ((team_id, user_id), apps) in told_together {
            self.report(team_id, user_id, apps).await?;
        }

        Ok(())
    }

    async fn report(&self, team_id: String, user_id: String, apps: Vec<DisconnectedApp>) -> Result {
        let messenger = self.find_messenger(&team_id).await?;
        let mut app_ids = Vec::new();
        let mut transaction = self.db.begin().await?;

        for app in apps {
            if queries::update_app_disconnection_reported(&mut *transaction, &app).await? {
                app_ids.push(app.app_id.clone());
                let (key, event) = app.event()?;
                queries::create_received_event(&mut *transaction, &key, &event).await?;
            }
        }

        if let Some(bot_id) = messenger.filter(|_| !app_ids.is_empty()) {
            let notice = SlackDisconnectionNoticeRequested { bot_id, team_id, user_id, app_ids };
            let key = format!("{}:{}", SlackDisconnectionNoticeRequested::NAME, Uuid::now_v7());
            let event = PluginEvent { key: Some(key.clone()), ..notice.event()? };
            queries::create_received_event(&mut *transaction, &key, &event).await?;
        }

        transaction.commit().await?;
        self.signals.inbox.notify_one();
        Ok(())
    }

    async fn find_messenger(&self, team_id: &str) -> Result<Option<Uuid>> {
        for app in queries::list_installed_apps(&self.db, team_id).await? {
            let Some(sealed) = &app.bot_token_sealed else {
                continue;
            };
            let token = self.listener.core().open(sealed).await?;

            match timeout(CHECK_LIMIT, self.api.identify(&token)).await {
                Ok(Err(error)) if error.rejects_token() => {}
                _ => return Ok(Some(app.bot_id)),
            }
        }

        Ok(None)
    }

    async fn hold(self, app: ListeningApp) {
        let mut sockets = JoinSet::new();
        let mut wait = SHORTEST_WAIT;

        loop {
            while sockets.try_join_next().is_some() {}
            let began = Instant::now();

            let problem = match self.connect(&app).await {
                Ok((socket, lifetime)) => {
                    info!(app_id = app.app_id, "a slack app is connected");
                    let (leave, left) = oneshot::channel();
                    sockets.spawn(self.clone().follow(app.app_id.clone(), socket, lifetime, leave));

                    match left.await {
                        Ok(Leaving::Refreshed) if began.elapsed() > SHORTEST_WAIT => {
                            wait = SHORTEST_WAIT;
                            continue;
                        }
                        Ok(Leaving::Refreshed) => None,
                        Ok(Leaving::Lost(problem)) => Some(problem),
                        Err(_) => Some(Problem::passing("the connection ended")),
                    }
                }
                Err(error) => Some(error.into()),
            };

            if let Some(problem) = problem {
                warn!(app_id = app.app_id, reason = problem.reason, "a slack app isn't connected");
                self.record_problem(&app, &problem).await;
            }

            if began.elapsed() > LONGEST_WAIT {
                wait = SHORTEST_WAIT;
            }

            sleep(wait).await;
            wait = (wait * 2).min(LONGEST_WAIT);
        }
    }

    async fn connect(&self, app: &ListeningApp) -> Result<(Socket, Option<Duration>)> {
        self.check_bot_token(app).await?;
        let token = self.listener.core().open(&app.app_token_sealed).await?;
        let token = SlackApiToken::new(SlackApiTokenValue(token));
        let mut socket = self.api.open_socket(&token).await?;

        let greeting = timeout(HELLO_LIMIT, socket.next()).await;
        let greeting = greeting.map_err(|_| SlackApiError::unavailable("Slack didn't greet Tanuki"))??;

        let (connection_info, DebugInfo { approximate_connection_time }) = match greeting {
            SocketMessage::Hello { connection_info, debug_info } => (connection_info, debug_info),
            SocketMessage::Disconnect { reason } if reason == SOCKET_MODE_OFF => {
                return Err(SlackApiError::refused(describe_end(&reason)).into());
            }
            SocketMessage::Disconnect { reason } => {
                return Err(SlackApiError::unavailable(describe_end(&reason)).into());
            }
            _ => return Err(SlackApiError::unavailable("Slack didn't greet Tanuki").into()),
        };

        if connection_info.app_id != app.app_id {
            queries::update_app_token_refused(&self.db, app, &SlackError::ForeignAppToken.to_string())
                .await?;
            self.signals.apps.notify_one();
            return Err(SlackError::ForeignAppToken.into());
        }

        queries::update_app_connected(&self.db, app).await?;
        Ok((socket, approximate_connection_time.map(Duration::from_secs)))
    }

    async fn check_bot_token(&self, listening: &ListeningApp) -> Result {
        let Some(app) = queries::find_app(&self.db, listening.id).await? else {
            return Ok(());
        };
        let Some(sealed) = app.bot_token_sealed else {
            return Ok(());
        };

        let token = self.listener.core().open(&sealed).await?;

        match timeout(CHECK_LIMIT, self.api.identify(&token)).await {
            Ok(Err(error)) if error.kills_token() => {
                let reason = SlackError::RejectedBotToken.to_string();
                queries::update_app_bot_token_refused(&self.db, app.id, &sealed, &reason).await?;
                self.signals.apps.notify_one();
                Err(SlackError::RejectedBotToken.into())
            }
            Ok(Err(error)) if error.rejects_token() => Err(SlackError::RejectedBotToken.into()),
            _ => Ok(()),
        }
    }

    async fn follow(
        self,
        app_id: String,
        mut socket: Socket,
        lifetime: Option<Duration>,
        leave: oneshot::Sender<Leaving>,
    ) {
        let mut leave = Some(leave);
        let mut deadline = Instant::now() + lifetime.map_or(LIST_EVERY * 60, replace_after);

        loop {
            let message = tokio::select! {
                message = socket.next() => message,
                () = sleep_until(deadline) => {
                    let Some(leave) = leave.take() else {
                        return;
                    };
                    let _ = leave.send(Leaving::Refreshed);
                    deadline = Instant::now() + DRAIN_LIMIT;
                    continue;
                }
            };

            let handled = match message {
                Ok(SocketMessage::Disconnect { reason }) => {
                    if let Some(leave) = leave.take() {
                        let leaving = match &*reason {
                            SOCKET_MODE_OFF => {
                                Leaving::Lost(Problem { reason: describe_end(&reason), needs_person: true })
                            }
                            _ => Leaving::Refreshed,
                        };
                        let _ = leave.send(leaving);
                        deadline = Instant::now() + DRAIN_LIMIT;
                    }
                    Ok(())
                }
                Ok(message) => self.take(&app_id, &mut socket, message).await,
                Err(error) => Err(error.into()),
            };

            if let Err(error) = handled {
                if let Some(leave) = leave.take() {
                    let _ = leave.send(Leaving::Lost(error.into()));
                }
                return;
            }
        }
    }

    async fn take(&self, app_id: &str, socket: &mut Socket, message: SocketMessage) -> Result {
        let envelope_id = match message {
            SocketMessage::EventsApi { envelope_id, payload } => {
                match payload {
                    Payload::Event(callback) => self.store(app_id, *callback).await?,
                    Payload::Unread(_) => warn!(app_id, envelope_id, "a slack event can't be read"),
                }
                envelope_id
            }
            SocketMessage::Interactive { envelope_id } | SocketMessage::SlashCommands { envelope_id } => {
                envelope_id
            }
            SocketMessage::Hello { .. } | SocketMessage::Disconnect { .. } | SocketMessage::Unknown => {
                return Ok(());
            }
        };

        Ok(socket.acknowledge(&envelope_id).await?)
    }

    async fn store(&self, app_id: &str, callback: Callback) -> Result {
        let received_at = Utc::now();
        let retries = ExponentialBuilder::default().with_max_times(STORE_ATTEMPTS).with_jitter();
        let intake = Intake { db: &self.db };
        let read = || intake.read(app_id, callback.clone());
        let Some(mut event) = read.retry(retries).await? else {
            return Ok(());
        };

        event.occurred_at.get_or_insert(received_at);
        let key = event.key.clone().ok_or(SlackError::Event)?;
        (|| queries::create_received_event(&self.db, &key, &event)).retry(retries).await?;
        self.signals.inbox.notify_one();
        Ok(())
    }

    async fn deliver_received(&self) {
        let mut wait = SHORTEST_WAIT;

        loop {
            match self.deliver_batch().await {
                Ok(true) => wait = SHORTEST_WAIT,
                Ok(false) => {
                    wait = SHORTEST_WAIT;
                    tokio::select! {
                        () = self.signals.inbox.notified() => {}
                        () = sleep(LOOK_EVERY) => {}
                    }
                }
                Err(error) => {
                    warn!(%error, "slack events are waiting to be delivered");
                    sleep(wait).await;
                    wait = (wait * 2).min(LONGEST_WAIT);
                }
            }
        }
    }

    async fn deliver_batch(&self) -> Result<bool> {
        let received = queries::list_received_events(&self.db, BATCH).await?;

        if received.is_empty() {
            return Ok(false);
        }

        let ids: Vec<_> = received.iter().map(|received| received.id).collect();
        let events = received.into_iter().map(|received| received.event.0).collect();

        for (event, refusal) in self.listener.deliver_or_skip(events).await? {
            error!(key = event.key, %refusal, "a slack event can't be stored, so it is skipped");
        }

        queries::delete_received_events(&self.db, &ids).await?;
        Ok(true)
    }

    async fn record_problem(&self, app: &ListeningApp, problem: &Problem) {
        let Problem { reason, needs_person } = problem;

        if let Err(error) = queries::update_app_disconnected(&self.db, app, reason, *needs_person).await {
            warn!(app_id = app.app_id, %error, "a slack app's problem can't be recorded");
        }
    }
}

fn replace_after(lifetime: Duration) -> Duration {
    lifetime.saturating_sub(REPLACE_BEFORE_END).max(lifetime / 2)
}

fn describe_end(reason: &str) -> String {
    match reason {
        SOCKET_MODE_OFF => "Socket Mode is turned off in the app's settings.".to_owned(),
        reason => format!("Slack ended the connection: {reason}"),
    }
}
