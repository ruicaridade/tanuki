use std::fs::{create_dir_all, write};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::json;
use sqlx::{Connection, PgConnection, query, query_scalar};
use tanuki::axum::extract::{Request, State};
use tanuki::axum::middleware::{Next, from_fn_with_state};
use tanuki::axum::response::{IntoResponse, Response};
use tanuki::axum::routing::get;
use tanuki::axum::{Json, Router, serve};
use tanuki::hooks::Hook;
use tanuki::http::StatusCode;
use tanuki::plugin::{HookSource, PartHealth, PartState, Plugin as CorePlugin};
use tanuki::prelude::{Arc, Db, Occurrence, Uuid, plugin};
use tanuki::schema::JsonObject;
use tanuki::settings::Settings;
use tanuki_core::queries::listener::{PluginListener, list_listeners};
use tanuki_core::{Running, Tanuki};
use tanuki_plugin::protocol::{HookCall, PluginEvent, ProgramState};
use tanuki_plugin::{Listener, Plugin, Refusal, async_trait};
use tanuki_testing::{Database, Shutdown, scope, settings};
use tempfile::TempDir;
use tokio::net::TcpListener;
use tokio::time::{sleep, timeout};

const HEARD: &str = "ears.word.heard";
const ONE: &str = "ears.word.heard:one";
const TWO: &str = "ears.word.heard:two";
const PANIC: &str = "ears.word.heard:panic";
const PATIENCE: Duration = Duration::from_secs(30);
const PAUSE: Duration = Duration::from_millis(20);

#[derive(Default)]
struct Service {
    unread: Mutex<Vec<PluginEvent>>,
    acknowledged: Mutex<Vec<String>>,
    refused: Mutex<Vec<String>>,
    listeners: AtomicUsize,
    active: AtomicUsize,
    is_down: AtomicBool,
    is_broken: AtomicBool,
    loses_confirmation: AtomicBool,
}

impl Service {
    fn say(&self, event_type: &str, key: &str) {
        self.say_all([word(event_type, key)]);
    }

    fn say_all(&self, events: impl IntoIterator<Item = PluginEvent>) {
        self.unread.lock().unwrap().extend(events);
    }

    fn has_acknowledged(&self, key: &str) -> bool {
        self.acknowledged.lock().unwrap().iter().any(|known| known == key)
    }
}

fn word(event_type: &str, key: &str) -> PluginEvent {
    PluginEvent { event_type: event_type.to_owned(), key: Some(key.to_owned()), ..PluginEvent::default() }
}

struct Active<'a>(&'a AtomicUsize);

impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

struct Ears(Arc<Service>);

#[async_trait]
impl Plugin for Ears {
    async fn listen(&self, listener: Listener) -> tanuki_plugin::Result {
        let service = &self.0;
        service.listeners.fetch_add(1, Ordering::SeqCst);
        assert_eq!(service.active.fetch_add(1, Ordering::SeqCst), 0);
        let _active = Active(&service.active);

        if service.is_down.swap(false, Ordering::SeqCst) {
            return Err(Refusal::new("the service is down"));
        }

        loop {
            let events = service.unread.lock().unwrap().clone();

            if events.is_empty() {
                sleep(PAUSE).await;
                continue;
            }

            let skipped = listener.deliver_or_skip(events.clone()).await?;

            for event in &events {
                let key = event.key.clone().unwrap();

                if !skipped.iter().any(|(refused, _)| refused.key == event.key) {
                    assert!(listener.core().find_event(&key).await?.is_some());
                    service.acknowledged.lock().unwrap().push(key);
                }
            }

            let reasons = skipped.into_iter().map(|(_, refusal)| refusal.to_string());
            service.refused.lock().unwrap().extend(reasons);
            service.unread.lock().unwrap().drain(..events.len());
        }
    }

    async fn hook(&self, _call: HookCall) -> tanuki_plugin::Result<Vec<PluginEvent>> {
        Ok(Vec::new())
    }
}

#[plugin("trap", roles(HookSource))]
#[derive(Default)]
struct Trap {
    has_panicked: AtomicBool,
}

impl CorePlugin for Trap {}

#[async_trait]
impl HookSource for Trap {
    async fn matching(&self, _: &Db, event: &Occurrence) -> tanuki::Result<Vec<Hook>> {
        let panics = event.envelope.key.as_deref() == Some(PANIC);
        assert!(!panics || self.has_panicked.swap(true, Ordering::SeqCst), "the trap closed");
        Ok(Vec::new())
    }

    fn resolve(&self, _: &str) -> Option<Hook> {
        None
    }
}

struct Listening {
    service: Arc<Service>,
    settings: Settings,
    questions: Option<TcpListener>,
    _database: Database,
    _bundled: TempDir,
}

impl Listening {
    async fn open(service: Service) -> Self {
        let (database, bundled, service) =
            (Database::create().await, TempDir::new().unwrap(), Arc::new(service));
        let manifest = json!({
            "name": "ears",
            "description": "Hears words.",
            "run": ["ears"],
            "listens": true,
            "events": [{
                "type": HEARD,
                "schema": { "type": "object", "properties": { "text": { "type": "string" } } },
            }],
            "hooks": [{ "name": "note", "event": HEARD, "partition": "ears:{text}" }],
        });
        create_dir_all(bundled.path().join("ears")).unwrap();
        write(bundled.path().join("ears/plugin.json"), manifest.to_string()).unwrap();

        let state = get(async |State(service): State<Arc<Service>>| {
            Json(if service.is_broken.load(Ordering::SeqCst) {
                ProgramState::Failed
            } else {
                ProgramState::Running
            })
        });
        let ears = tanuki_plugin::router(Ears(service.clone()))
            .merge(Router::new().route("/", state).with_state(service.clone()));
        let hosted =
            Router::new().nest("/ears", ears).layer(from_fn_with_state(service.clone(), lose_confirmation));
        let (host, listener) = bind().await;
        tokio::spawn(async move { serve(listener, hosted).await.unwrap() });

        let (questions, listener) = bind().await;
        let settings = Settings {
            plugins: vec!["ears".to_owned()],
            bundled_plugins: Some(bundled.path().to_owned()),
            plugin_host_url: Some(host.parse().unwrap()),
            plugin_api_url: Some(questions.parse().unwrap()),
            plugin_host_token: Some("a token that only the plugin host and Tanuki know".to_owned().into()),
            secret_key: Some(Uuid::now_v7().to_string().into()),
            ..settings(&database.url)
        };
        Tanuki::new(settings.clone()).unwrap().migrate().await.unwrap();
        Self { service, settings, questions: Some(listener), _database: database, _bundled: bundled }
    }

    async fn start(&mut self) -> Running {
        let mut running = self.prepare().await;
        running.listen();
        running
    }

    async fn prepare(&mut self) -> Running {
        let tanuki = Tanuki::new(self.settings.clone()).unwrap().plugin(Trap::default());
        let running = tanuki.start().await.unwrap();

        if let Some(listener) = self.questions.take() {
            let questions = running.questions.clone();
            tokio::spawn(async move { serve(listener, questions).await.unwrap() });
        }

        running
    }

    async fn connect(&self) -> PgConnection {
        PgConnection::connect(&self.settings.database_url).await.unwrap()
    }

    async fn count_events(&self) -> i64 {
        let count = query_scalar("SELECT count(*) FROM events WHERE type = $1").bind(HEARD);
        count.fetch_one(&mut self.connect().await).await.unwrap()
    }
}

async fn lose_confirmation(State(service): State<Arc<Service>>, request: Request, next: Next) -> Response {
    if request.uri().path().ends_with("/confirm") && service.loses_confirmation.swap(false, Ordering::SeqCst)
    {
        return StatusCode::GATEWAY_TIMEOUT.into_response();
    }

    next.run(request).await
}

async fn bind() -> (String, TcpListener) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    (format!("http://{}", listener.local_addr().unwrap()), listener)
}

async fn until(happened: impl AsyncFn() -> bool) {
    let waited = async {
        while !happened().await {
            sleep(PAUSE).await;
        }
    };
    timeout(PATIENCE, waited).await.expect("it never happened");
}

async fn is_connected(running: &Running) -> bool {
    let listeners = list_listeners(scope(running).db()).await.unwrap();
    listeners.iter().any(|listener| listener.connected_at.is_some())
}

async fn health(running: &Running) -> PartHealth {
    let plugins = running.context.registry.plugins();
    let ears = plugins.iter().find(|plugin| plugin.name() == "ears").unwrap();
    ears.health_source().unwrap().health(&scope(running)).await.unwrap()
}

async fn state(running: &Running) -> PluginListener {
    list_listeners(scope(running).db()).await.unwrap().remove(0)
}

#[tokio::test]
async fn a_batch_is_confirmed_only_after_its_events_are_stored() {
    let mut listening = Listening::open(Service::default()).await;
    let running = listening.start().await;
    let mut other = listening.connect().await;
    let mut holding = other.begin().await.unwrap();
    query("INSERT INTO event_keys (key) VALUES ($1)").bind(ONE).execute(&mut *holding).await.unwrap();

    listening.service.say(HEARD, ONE);
    until(async || is_connected(&running).await).await;
    sleep(Duration::from_secs(1)).await;
    assert!(!listening.service.has_acknowledged(ONE));

    holding.rollback().await.unwrap();
    until(async || listening.service.has_acknowledged(ONE)).await;
    assert_eq!(listening.count_events().await, 1);
    running.stop(Shutdown::Interrupted).await;
}

#[tokio::test]
async fn a_batch_whose_confirmation_was_lost_comes_again_and_counts_once() {
    let service = Service { loses_confirmation: true.into(), ..Service::default() };
    let mut listening = Listening::open(service).await;
    let running = listening.start().await;

    listening.service.say(HEARD, ONE);
    until(async || listening.service.has_acknowledged(ONE)).await;

    assert_eq!(listening.service.listeners.load(Ordering::SeqCst), 2);
    assert_eq!(listening.count_events().await, 1);
    assert!(state(&running).await.last_error.is_some());
    running.stop(Shutdown::Interrupted).await;
}

#[tokio::test]
async fn refused_events_are_skipped_and_hold_up_nothing() {
    let mut listening = Listening::open(Service::default()).await;
    let running = listening.start().await;
    let long: String = (0..200).map(|_| Uuid::new_v4().simple().to_string()).collect();
    let text = |text: String| JsonObject::from_iter([("text".to_owned(), text.into())]);

    let refused = [
        word("ears.word.unknown", "ears.word.unknown:one"),
        word(HEARD, "one"),
        word(HEARD, "ears.word.heard:"),
        word(HEARD, "ears.word.heard:\0"),
        word(HEARD, &format!("{HEARD}:{long}")),
        PluginEvent {
            occurred_at: Some("-9999-01-01T00:00:00Z".parse().unwrap()),
            ..word(HEARD, "ears.word.heard:early")
        },
        PluginEvent { delay_seconds: Some(u64::MAX), ..word(HEARD, "ears.word.heard:late") },
        PluginEvent { data: text(long), ..word(HEARD, "ears.word.heard:partition") },
    ];
    let count = refused.len();
    listening.service.say_all([PluginEvent { data: text("a\0b".to_owned()), ..word(HEARD, ONE) }]);
    listening.service.say_all(refused);
    listening.service.say(HEARD, TWO);
    until(async || listening.service.has_acknowledged(TWO)).await;

    assert!(listening.service.has_acknowledged(ONE));
    assert_eq!(listening.count_events().await, 2);
    assert_eq!(listening.service.refused.lock().unwrap().len(), count);
    assert_eq!(listening.service.listeners.load(Ordering::SeqCst), 1);
    assert!(state(&running).await.last_error.is_some());
    running.stop(Shutdown::Interrupted).await;
}

#[tokio::test]
async fn a_panic_lets_go_of_the_listener_and_is_recorded() {
    let mut listening = Listening::open(Service::default()).await;
    let running = listening.start().await;

    listening.service.say(HEARD, PANIC);
    until(async || listening.service.has_acknowledged(PANIC)).await;

    assert_eq!(listening.service.listeners.load(Ordering::SeqCst), 2);
    assert!(state(&running).await.last_error.unwrap().contains("panicked"));
    running.stop(Shutdown::Interrupted).await;
}

#[tokio::test]
async fn nobody_listens_before_plugins_can_ask_tanuki() {
    let mut listening = Listening::open(Service::default()).await;
    let mut running = listening.prepare().await;

    sleep(Duration::from_secs(1)).await;
    assert_eq!(listening.service.listeners.load(Ordering::SeqCst), 0);

    running.listen();
    until(async || is_connected(&running).await).await;
    running.stop(Shutdown::Interrupted).await;
}

#[tokio::test]
async fn health_says_whether_a_plugin_listens() {
    let mut listening = Listening::open(Service::default()).await;
    let mut running = listening.prepare().await;
    let unconnected = health(&running).await;
    assert!(matches!(unconnected.state, PartState::NotWorking { .. }));

    running.listen();
    until(async || is_connected(&running).await).await;
    let connected = health(&running).await;
    assert_eq!(connected.state, PartState::Working { note: None });
    assert_eq!(connected.since, state(&running).await.connected_at);

    listening.service.is_broken.store(true, Ordering::SeqCst);
    let broken = health(&running).await;
    assert!(matches!(broken.state, PartState::NotWorking { .. }));
    assert_ne!(broken.state, unconnected.state);
    running.stop(Shutdown::Interrupted).await;
}

#[tokio::test]
async fn tanuki_reconnects_after_an_error_and_keeps_its_reason() {
    let mut listening = Listening::open(Service { is_down: true.into(), ..Service::default() }).await;
    let running = listening.start().await;

    listening.service.say(HEARD, ONE);
    until(async || listening.service.has_acknowledged(ONE)).await;

    let state = state(&running).await;
    assert_eq!(state.last_error.as_deref(), Some("the service is down"));
    assert!(state.connected_at > state.last_error_at);
    running.stop(Shutdown::Interrupted).await;
}

#[tokio::test]
async fn only_one_of_two_tanukis_listens_and_the_other_takes_over() {
    let mut listening = Listening::open(Service::default()).await;
    let first = listening.start().await;
    until(async || is_connected(&first).await).await;
    let second = listening.start().await;

    sleep(Duration::from_secs(6)).await;
    assert_eq!(listening.service.listeners.load(Ordering::SeqCst), 1);

    listening.service.say(HEARD, ONE);
    until(async || listening.service.has_acknowledged(ONE)).await;

    let listeners = listening.service.listeners.load(Ordering::SeqCst);
    first.stop(Shutdown::Interrupted).await;
    until(async || listening.service.listeners.load(Ordering::SeqCst) > listeners).await;
    until(async || is_connected(&second).await).await;
    second.stop(Shutdown::Interrupted).await;
}
