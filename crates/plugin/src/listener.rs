use std::collections::HashMap;
use std::convert::Infallible;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::body::{Body, Bytes};
use axum::extract::{DefaultBodyLimit, State};
use axum::response::Response;
use axum::routing::post;
use axum::{Json, Router};
use futures::stream::unfold;
use serde_json::Map;
use tanuki_protocol::{
    BatchConfirmation, CoreAccess, LARGEST_BATCH, LARGEST_BATCH_BYTES, LARGEST_PLUGIN_MESSAGE,
    LISTENER_SIGN_SECONDS, LISTENER_SILENCE_SECONDS, ListenRequest, ListenerMessage, ListenerRenewal,
    PluginEvent,
};
use tokio::sync::mpsc::{self, WeakSender};
use tokio::sync::{Mutex as AsyncMutex, Semaphore, oneshot, watch};
use tokio::time::{Instant, MissedTickBehavior, interval, sleep_until};
use tracing::warn;
use uuid::Uuid;

use crate::Plugin;
use crate::core::Core;
use crate::refusal::{Refusal, Result};
use crate::routes::answer;

const SIGN_EVERY: Duration = Duration::from_secs(LISTENER_SIGN_SECONDS);
const LONGEST_SILENCE: Duration = Duration::from_secs(LISTENER_SILENCE_SECONDS);
const UNCONFIRMED_BATCHES: usize = 8;

#[derive(Clone)]
pub struct Listener(Arc<Connection>);

impl Listener {
    pub fn core(&self) -> Core {
        lock(&self.0.access).clone().into()
    }

    pub async fn deliver(&self, events: Vec<PluginEvent>) -> Result {
        if events.is_empty() {
            return Ok(());
        }

        if events.len() > LARGEST_BATCH {
            return Err(Refusal::refused(format!("a batch holds at most {LARGEST_BATCH} events")));
        }

        if let Some(PluginEvent { event_type, .. }) = events.iter().find(|event| !is_keyed(event)) {
            return Err(Refusal::refused(format!("{event_type} needs a key that starts with {event_type}:")));
        }

        let connection = &self.0;
        let id = connection.batches.fetch_add(1, Ordering::Relaxed);
        let line = write(&ListenerMessage::Batch { id, events })?;

        if line.len() > LARGEST_BATCH_BYTES {
            return Err(Refusal::refused(format!("a batch holds at most {LARGEST_BATCH_BYTES} bytes")));
        }

        let _place = connection.places.acquire().await.map_err(|_| ended())?;
        let (confirm, confirmed) = oneshot::channel();
        let _waiting = Waiting::new(connection, id, confirm)?;
        let lines = connection.lines.upgrade().ok_or_else(ended)?;
        lines.send(line).await.map_err(|_| ended())?;
        drop(lines);
        confirmed.await.map_err(|_| ended())?
    }

    pub async fn deliver_or_skip(&self, events: Vec<PluginEvent>) -> Result<Vec<(PluginEvent, Refusal)>> {
        let mut skipped = Vec::new();

        for batch in events.chunks(LARGEST_BATCH) {
            if batch.len() > 1 && self.is_delivered(batch).await? {
                continue;
            }

            for event in batch {
                match self.deliver(vec![event.clone()]).await {
                    Err(refusal) if refusal.0.permanent => {
                        warn!(event_type = event.event_type, %refusal, "skipped an event that Tanuki refuses");
                        skipped.push((event.clone(), refusal));
                    }
                    delivered => delivered?,
                }
            }
        }

        Ok(skipped)
    }

    async fn is_delivered(&self, batch: &[PluginEvent]) -> Result<bool> {
        match self.deliver(batch.to_vec()).await {
            Ok(()) => Ok(true),
            Err(Refusal(failure)) if failure.permanent => Ok(false),
            Err(error) => Err(error),
        }
    }
}

struct Waiting<'a> {
    connection: &'a Connection,
    id: u64,
}

impl<'a> Waiting<'a> {
    fn new(connection: &'a Connection, id: u64, confirm: oneshot::Sender<Result>) -> Result<Self> {
        let mut waiting = lock(&connection.waiting);
        waiting.as_mut().ok_or_else(ended)?.insert(id, confirm);
        drop(waiting);
        Ok(Self { connection, id })
    }
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        if let Some(waiting) = lock(&self.connection.waiting).as_mut() {
            waiting.remove(&self.id);
        }
    }
}

struct Connection {
    id: Uuid,
    access: Mutex<CoreAccess>,
    heard: watch::Sender<Instant>,
    batches: AtomicU64,
    places: Semaphore,
    waiting: Mutex<Option<HashMap<u64, oneshot::Sender<Result>>>>,
    lines: WeakSender<Bytes>,
}

impl Connection {
    async fn silent(&self) {
        let mut heard = self.heard.subscribe();

        loop {
            let deadline = *heard.borrow_and_update() + LONGEST_SILENCE;

            tokio::select! {
                () = sleep_until(deadline) => return,
                changed = heard.changed() => if changed.is_err() { return },
            }
        }
    }

    fn close(&self) {
        self.places.close();
        lock(&self.waiting).take();
    }
}

struct Closing(Arc<Connection>);

impl Drop for Closing {
    fn drop(&mut self) {
        self.0.close();
    }
}

pub(crate) struct Listening {
    current: watch::Sender<Option<Arc<Connection>>>,
    stopped: watch::Sender<bool>,
    only_one: Arc<AsyncMutex<()>>,
}

impl Default for Listening {
    fn default() -> Self {
        Self {
            current: watch::Sender::new(None),
            stopped: watch::Sender::new(false),
            only_one: Arc::default(),
        }
    }
}

impl Listening {
    pub(crate) fn stop(&self) {
        self.stopped.send_replace(true);
    }

    fn find(&self, listener_id: Uuid) -> Result<Arc<Connection>> {
        let current = self.current.borrow().clone();
        let found = current.filter(|connection| connection.id == listener_id);
        let connection = found.ok_or_else(|| Refusal::refused("this listener has ended"))?;
        connection.heard.send_replace(Instant::now());
        Ok(connection)
    }

    async fn replaced(&self, listener_id: Uuid) {
        let is_other = |current: &Option<Arc<Connection>>| {
            current.as_ref().is_none_or(|connection| connection.id != listener_id)
        };
        let _ = self.current.subscribe().wait_for(is_other).await;
    }

    async fn stopping(&self) {
        let _ = self.stopped.subscribe().wait_for(|stopped| *stopped).await;
    }
}

struct Served<P> {
    plugin: Arc<P>,
    listening: Arc<Listening>,
}

pub(crate) fn listening_routes<P: Plugin>(plugin: Arc<P>, listening: Arc<Listening>) -> Router {
    Router::new()
        .route("/listen", post(listen::<P>))
        .route("/listen/renew", post(renew::<P>))
        .route("/listen/confirm", post(confirm::<P>))
        .layer(DefaultBodyLimit::max(LARGEST_PLUGIN_MESSAGE))
        .with_state(Arc::new(Served { plugin, listening }))
}

async fn listen<P: Plugin>(
    State(served): State<Arc<Served<P>>>,
    Json(asked): Json<ListenRequest>,
) -> Response {
    let (lines, written) = mpsc::channel(UNCONFIRMED_BATCHES);
    let connection = Arc::new(Connection {
        id: asked.listener_id,
        access: Mutex::new(asked.core),
        heard: watch::Sender::new(Instant::now()),
        batches: AtomicU64::new(1),
        places: Semaphore::new(UNCONFIRMED_BATCHES),
        waiting: Mutex::new(Some(HashMap::new())),
        lines: lines.downgrade(),
    });
    served.listening.current.send_replace(Some(connection.clone()));
    tokio::spawn(run(served, connection, lines));

    let written = unfold(written, async |mut written| {
        let line = written.recv().await?;
        Some((Ok::<_, Infallible>(line), written))
    });
    Response::new(Body::from_stream(written))
}

async fn renew<P: Plugin>(
    State(served): State<Arc<Served<P>>>,
    Json(renewal): Json<ListenerRenewal>,
) -> Response {
    answer(served.listening.find(renewal.listener_id).map(|connection| {
        *lock(&connection.access) = renewal.core;
        Map::new()
    }))
}

async fn confirm<P: Plugin>(
    State(served): State<Arc<Served<P>>>,
    Json(confirmation): Json<BatchConfirmation>,
) -> Response {
    answer(served.listening.find(confirmation.listener_id).map(|connection| {
        let waiting = lock(&connection.waiting).as_mut().and_then(|all| all.remove(&confirmation.batch_id));

        if let Some(waiting) = waiting {
            let _ = waiting.send(confirmation.refused.map_or(Ok(()), |refused| Err(Refusal(refused))));
        }

        Map::new()
    }))
}

async fn run<P: Plugin>(served: Arc<Served<P>>, connection: Arc<Connection>, lines: mpsc::Sender<Bytes>) {
    let _closing = Closing(connection.clone());
    let listening = &served.listening;
    let listen = async {
        let _only_one = listening.only_one.lock().await;
        served.plugin.listen(Listener(connection.clone())).await
    };

    let ended = tokio::select! {
        ended = listen => ended,
        () = give_signs(&lines) => return,
        () = connection.silent() => return,
        () = listening.replaced(connection.id) => return,
        () = listening.stopping() => return,
    };

    if let Err(Refusal(failure)) = ended
        && let Ok(line) = write(&ListenerMessage::Failed { failure })
    {
        let _ = lines.send(line).await;
    }
}

async fn give_signs(lines: &mpsc::Sender<Bytes>) {
    let Ok(sign) = write(&ListenerMessage::Alive) else {
        return;
    };
    let mut signs = interval(SIGN_EVERY);
    signs.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            () = lines.closed() => return,
            _ = signs.tick() => {}
        }

        if lines.send(sign.clone()).await.is_err() {
            return;
        }
    }
}

fn write(message: &ListenerMessage) -> Result<Bytes> {
    let mut line = serde_json::to_vec(message).map_err(Refusal::permanent)?;
    line.push(b'\n');
    Ok(line.into())
}

fn is_keyed(event: &PluginEvent) -> bool {
    let key = event.key.as_deref().and_then(|key| key.strip_prefix(&event.event_type));
    key.and_then(|key| key.strip_prefix(':')).is_some_and(|own| !own.is_empty())
}

fn ended() -> Refusal {
    Refusal::new("Tanuki stopped listening before it confirmed these events")
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use axum::body::to_bytes;
    use axum::http::Request;
    use axum::http::header::CONTENT_TYPE;
    use serde::Serialize;
    use tokio::time::{sleep, timeout};
    use tower::ServiceExt;

    use super::*;
    use crate::async_trait;
    use crate::routes::router;

    struct Patient;

    #[async_trait]
    impl Plugin for Patient {
        async fn listen(&self, listener: Listener) -> Result {
            sleep(LONGEST_SILENCE * 3).await;
            Err(Refusal::new(listener.core().public_url()))
        }
    }

    async fn ask(router: &Router, path: &str, body: &impl Serialize) -> Body {
        let request = Request::post(path).header(CONTENT_TYPE, "application/json");
        let request = request.body(Body::from(serde_json::to_vec(body).unwrap())).unwrap();
        let response = router.clone().oneshot(request).await.unwrap();
        assert!(response.status().is_success());
        response.into_body()
    }

    fn access(public_url: &str) -> CoreAccess {
        CoreAccess {
            url: String::new(),
            token: String::new(),
            public_url: public_url.to_owned(),
            turn_timeout_seconds: 1,
        }
    }

    async fn read(body: Body) -> String {
        String::from_utf8(to_bytes(body, usize::MAX).await.unwrap().into()).unwrap()
    }

    #[tokio::test(start_paused = true)]
    async fn a_listener_ends_when_tanuki_goes_silent() {
        let router = router(Patient);
        let request = ListenRequest { listener_id: Uuid::from_u128(1), core: access("first") };
        let body = ask(&router, "/listen", &request).await;

        let said = timeout(LONGEST_SILENCE * 2, read(body)).await.unwrap();
        assert!(said.contains("alive") && !said.contains("failed"));
    }

    #[tokio::test(start_paused = true)]
    async fn renewals_keep_a_listener_and_bring_new_access() {
        let router = router(Patient);
        let listener_id = Uuid::from_u128(1);
        let request = ListenRequest { listener_id, core: access("first") };
        let body = ask(&router, "/listen", &request).await;
        let renewing = async {
            loop {
                sleep(SIGN_EVERY).await;
                drop(
                    ask(&router, "/listen/renew", &ListenerRenewal { listener_id, core: access("second") })
                        .await,
                );
            }
        };

        let said = tokio::select! {
            said = read(body) => said,
            () = renewing => unreachable!("renewing never ends"),
        };
        assert!(
            said.trim_end()
                .ends_with(r#""failure":{"message":"second","permanent":false,"unwritten":false}}"#)
        );
    }
}
