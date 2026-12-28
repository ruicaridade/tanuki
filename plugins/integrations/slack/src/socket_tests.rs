use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket};
use axum::extract::{Path, State, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, post};
use axum::{Json, Router, serve};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use chrono::{TimeDelta, Utc};
use serde_json::{Value, json};
use sqlx::{PgPool, query, query_scalar};
use tanuki_plugin::protocol::{PluginBot, PluginEvent};
use tanuki_testing::Database;
use tanuki_testing::program::{Program, admin, plugin_bot, sealed};
use tokio::net::TcpListener;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::time::sleep;
use uuid::Uuid;

use crate::api::SlackApi;
use crate::desk::Signals;
use crate::events::{
    Event, SlackAppDisconnected, SlackAppInstalled, SlackAppRequested, SlackAppSwitchRequested,
    SlackDisconnectionNoticeRequested, SlackMessageReceived,
};
use crate::manifest::BOT_SCOPES;
use crate::models::{App, CreatedApp, WorkspaceTokens};
use crate::schema::SlackAppStatus;
use crate::{Slack, queries};

const TEAM: &str = "T1";
const SCOUT: &str = "ASCOUT";
const MARLOWE: &str = "AMARLOWE";
const INSTALLER: &str = "UINSTALLER";
const ADDED_BY: &str = "UADDEDBY";
const A_WHILE: Duration = Duration::from_millis(400);
const PATIENCE: Duration = Duration::from_secs(15);

#[derive(Clone)]
struct Token {
    identity: Value,
    scopes: String,
    app_id: String,
}

struct Connection {
    app_id: String,
    messages: UnboundedSender<Value>,
}

#[derive(Default)]
struct Workplace {
    tokens: HashMap<String, Token>,
    refused: HashMap<String, String>,
    connections: Vec<Connection>,
    acknowledged: Vec<(usize, String)>,
    manifests: Vec<(String, Value)>,
    posts: Vec<(String, Value)>,
    guests: bool,
}

#[derive(Clone)]
struct SlackStandIn {
    address: String,
    workplace: Arc<Mutex<Workplace>>,
}

impl SlackStandIn {
    async fn open() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let slack = Self { address, workplace: Arc::default() };
        let router = Router::new()
            .route("/socket/{app_id}", any(connect))
            .route("/{method}", post(answer).get(answer))
            .with_state(slack.clone());
        tokio::spawn(async move { serve(listener, router).await.unwrap() });
        slack
    }

    fn know(&self, token: &str, app_id: &str, identity: Value) {
        let known = Token { identity, scopes: BOT_SCOPES.join(","), app_id: app_id.to_owned() };
        self.workplace.lock().unwrap().tokens.insert(token.to_owned(), known);
    }

    fn know_app(&self, app_id: &str) {
        let bot = json!({ "team_id": TEAM, "user_id": format!("U{app_id}"), "bot_id": format!("B{app_id}") });
        self.know(&bot_token(app_id), app_id, bot);
        self.know(&app_token(app_id), app_id, json!({ "app_id": app_id }));
    }

    fn refuse(&self, app_id: &str, error: &str) {
        self.workplace.lock().unwrap().refused.insert(app_id.to_owned(), error.to_owned());
    }

    fn accept(&self) {
        self.workplace.lock().unwrap().refused.clear();
    }

    fn posts(&self) -> Vec<(String, Value)> {
        self.workplace.lock().unwrap().posts.clone()
    }

    fn connections(&self, app_id: &str) -> Vec<usize> {
        let workplace = self.workplace.lock().unwrap();
        let connections = workplace.connections.iter().enumerate();
        connections.filter(|(_, known)| known.app_id == app_id).map(|(index, _)| index).collect()
    }

    async fn connected(&self, app_id: &str, count: usize) -> usize {
        eventually("the app connects", async || self.connections(app_id).get(count - 1).copied()).await
    }

    fn send(&self, connection: usize, message: Value) {
        self.workplace.lock().unwrap().connections[connection].messages.send(message).unwrap();
    }

    fn say(&self, connection: usize, envelope: &str, ts: &str) {
        let app_id = self.workplace.lock().unwrap().connections[connection].app_id.clone();
        let event = json!({
            "type": "message", "channel": "C1", "channel_type": "channel", "user": "U1", "ts": ts,
            "text": "Hello",
        });
        let payload = json!({
            "type": "event_callback", "api_app_id": app_id, "team_id": TEAM, "event_id": envelope,
            "event": event,
        });
        self.send(connection, json!({ "type": "events_api", "envelope_id": envelope, "payload": payload }));
    }

    fn acknowledged(&self, connection: usize, envelope: &str) -> usize {
        let workplace = self.workplace.lock().unwrap();
        let answers = workplace.acknowledged.iter();
        answers.filter(|(on, answered)| *on == connection && answered == envelope).count()
    }

    async fn wait_for(&self, connection: usize, envelope: &str) {
        eventually("the envelope is acknowledged", async || {
            (self.acknowledged(connection, envelope) > 0).then_some(())
        })
        .await;
    }

    fn manifests(&self) -> Vec<(String, Value)> {
        self.workplace.lock().unwrap().manifests.clone()
    }
}

async fn answer(
    State(slack): State<SlackStandIn>,
    Path(method): Path<String>,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let bearer = headers["authorization"].to_str().unwrap().trim_start_matches("Bearer ").to_owned();
    let body: Value = serde_json::from_slice(&body).unwrap_or_default();
    let mut workplace = slack.workplace.lock().unwrap();
    let known = workplace.tokens.get(&bearer).cloned();

    if let Some(error) = workplace.refused.get(&method).or_else(|| workplace.refused.get(&bearer)) {
        return Json(json!({ "ok": false, "error": error })).into_response();
    }

    if method.starts_with("apps.manifest.") {
        let manifest = serde_json::from_str(body["manifest"].as_str().unwrap()).unwrap();
        workplace.manifests.push((method.clone(), manifest));
        return Json(json!({ "ok": true, "app_id": SCOUT, "app_token": app_token(SCOUT) })).into_response();
    }

    let Some(known) = known else {
        return Json(json!({ "ok": false, "error": "invalid_auth" })).into_response();
    };

    let answer = match &*method {
        "auth.test" => {
            let mut identity = known.identity;
            identity["ok"] = true.into();
            return ([("x-oauth-scopes", known.scopes)], Json(identity)).into_response();
        }
        "users.lookupByEmail" => {
            let profile = json!({ "email": "admin@example.org" });
            let user = json!({ "id": INSTALLER, "is_restricted": workplace.guests, "profile": profile });
            json!({ "ok": true, "user": user })
        }
        "chat.postMessage" => {
            workplace.posts.push((bearer, body));
            json!({ "ok": true, "ts": "9.9" })
        }
        "bots.info" => json!({ "ok": true, "bot": { "app_id": known.app_id } }),
        "apps.connections.open" => match workplace.refused.get(&known.app_id) {
            Some(error) => json!({ "ok": false, "error": error }),
            None => {
                json!({ "ok": true, "url": format!("ws://{}/socket/{}", slack.address, known.app_id) })
            }
        },
        _ => json!({ "ok": true }),
    };
    Json(answer).into_response()
}

async fn connect(
    State(slack): State<SlackStandIn>,
    Path(app_id): Path<String>,
    upgrade: WebSocketUpgrade,
) -> Response {
    upgrade.on_upgrade(move |socket| hold(slack, app_id, socket))
}

async fn hold(slack: SlackStandIn, app_id: String, mut socket: WebSocket) {
    let (messages, mut waiting) = unbounded_channel();
    messages.send(json!({ "type": "hello", "connection_info": { "app_id": app_id } })).unwrap();
    let connection = {
        let mut workplace = slack.workplace.lock().unwrap();
        workplace.connections.push(Connection { app_id, messages });
        workplace.connections.len() - 1
    };

    loop {
        tokio::select! {
            Some(message) = waiting.recv() => {
                if socket.send(Message::text(message.to_string())).await.is_err() {
                    return;
                }
            }
            answer = socket.recv() => match answer {
                Some(Ok(Message::Text(answer))) => {
                    let answer: Value = serde_json::from_str(&answer).unwrap();
                    let envelope = answer["envelope_id"].as_str().unwrap().to_owned();
                    slack.workplace.lock().unwrap().acknowledged.push((connection, envelope));
                }
                Some(Ok(_)) => {}
                _ => return,
            },
        }
    }
}

#[derive(Default)]
struct Store {
    keys: Vec<String>,
    disconnections: Vec<PluginEvent>,
    notices: Vec<PluginEvent>,
    deliveries: usize,
    refused: HashSet<String>,
    holding: bool,
}

enum Kept {
    Stored,
    Refused,
    Unanswered,
}

struct Office {
    slack: SlackStandIn,
    program: Program,
    db: PgPool,
    workspace_id: Uuid,
    kept: Arc<Mutex<Store>>,
    signals: Arc<Signals>,
}

impl Office {
    async fn open() -> Self {
        let db = Database::migrated(concat!(env!("CARGO_MANIFEST_DIR"), "/migrations")).await;
        let slack = SlackStandIn::open().await;
        let api = Arc::new(SlackApi::reach(&format!("http://{}", slack.address)).unwrap());
        let signals: Arc<Signals> = Arc::default();
        let program = Program::start(Slack { api, db: db.clone(), signals: signals.clone() }).await;
        let tokens = WorkspaceTokens {
            team_id: TEAM.to_owned(),
            user_id: ADDED_BY.to_owned(),
            refresh_token_sealed: sealed("refresh"),
            access_token_sealed: sealed("access"),
            access_expires_at: Utc::now() + TimeDelta::days(1),
        };
        let workspace_id = queries::create_workspace(&db, &tokens).await.unwrap().id;
        Self { slack, program, db, workspace_id, kept: Arc::default(), signals }
    }

    async fn create(&self, app_id: &str) -> PluginBot {
        let bot = plugin_bot(&app_id.to_lowercase());
        queries::create_pending_app(&self.db, bot.id, self.workspace_id).await.unwrap();
        self.slack.know_app(app_id);
        let created = CreatedApp {
            app_id: app_id.to_owned(),
            app_token_sealed: Some(sealed(&app_token(app_id))),
            manifest_digest: "digest".to_owned(),
        };
        assert!(queries::update_app_created(&self.db, self.app(&bot).await.id, &created).await.unwrap());
        bot
    }

    async fn install(&self, app_id: &str) -> PluginBot {
        let bot = self.create(app_id).await;
        let id = self.app(&bot).await.id;
        let user_id = format!("U{app_id}");
        let token = sealed(&bot_token(app_id));
        assert!(
            queries::update_app_installed(&self.db, id, &token, &user_id, Some(INSTALLER)).await.unwrap()
        );
        bot
    }

    async fn install_with_webhook(&self, app_id: &str) -> PluginBot {
        let bot = self.install(app_id).await;
        query(
            "UPDATE slack_apps SET app_token_sealed = NULL, socket_mode = false, client_id = 'client',
                client_secret_sealed = 'sealed:client', signing_secret_sealed = 'sealed:signing'",
        )
        .execute(&self.db)
        .await
        .unwrap();
        bot
    }

    async fn app(&self, bot: &PluginBot) -> App {
        queries::get_bot_app(&self.db, bot.id, TEAM).await.unwrap()
    }

    async fn paste(&self, bot: &PluginBot, kind: &str, token: &str) -> (StatusCode, Value) {
        let route = format!("/bots/{{name}}/apps/{{team_id}}/{}", kind.replace('_', "-"));
        let mut request = self.program.web_request("PUT", &route);
        request.parameters = [("team_id".to_owned(), TEAM.to_owned())].into();
        request.bot = Some(bot.clone());
        request.user = Some(admin());
        request.body_base64 = STANDARD.encode(json!({ kind: token }).to_string());

        let answer = self.program.request(&request).await;
        let body = STANDARD.decode(answer.body_base64).unwrap();
        (StatusCode::from_u16(answer.status).unwrap(), serde_json::from_slice(&body).unwrap())
    }

    async fn listen(&self) {
        let mut listener = self.program.listen().await;
        let kept = self.kept.clone();

        tokio::spawn(async move {
            loop {
                let (batch_id, events) = listener.batch().await;

                match keep(&kept, events) {
                    Kept::Stored => listener.confirm(batch_id).await,
                    Kept::Refused => listener.refuse(batch_id).await,
                    Kept::Unanswered => {}
                }
            }
        });
    }

    async fn stored(&self, count: usize) -> BTreeSet<String> {
        eventually("Core stores the events", async || {
            let kept = self.kept.lock().unwrap();
            (kept.keys.len() >= count).then(|| kept.keys.iter().cloned().collect())
        })
        .await
    }

    async fn waiting(&self) -> i64 {
        let count = query_scalar("SELECT count(*) FROM slack_received_events");
        count.fetch_one(&self.db).await.unwrap()
    }

    async fn disconnections(&self) -> Vec<PluginEvent> {
        self.all_delivered().await;
        self.kept.lock().unwrap().disconnections.clone()
    }

    async fn let_time_pass(&self) {
        query(
            "UPDATE slack_apps SET connected_at = connected_at - interval '6 minutes',
                needs_person_since = needs_person_since - interval '6 minutes'",
        )
        .execute(&self.db)
        .await
        .unwrap();
        self.look().await;
    }

    async fn look(&self) {
        self.signals.apps.notify_one();
        sleep(A_WHILE).await;
    }

    async fn needing_someone(&self, count: i64) {
        eventually("the apps need someone", async || {
            self.signals.apps.notify_one();
            let needing =
                query_scalar("SELECT count(*) FROM slack_apps WHERE needs_person_since IS NOT NULL");
            let needing: i64 = needing.fetch_one(&self.db).await.unwrap();
            (needing == count).then_some(())
        })
        .await;
    }

    async fn reported(&self, count: usize) {
        eventually("the apps are reported", async || {
            (self.kept.lock().unwrap().disconnections.len() >= count).then_some(())
        })
        .await;
        assert_eq!(self.disconnections().await.len(), count);
    }

    async fn post_notices(&self) {
        self.all_delivered().await;
        let notices = std::mem::take(&mut self.kept.lock().unwrap().notices);

        for notice in notices {
            self.program.hook("post_disconnection_notice", notice).await.unwrap();
        }
    }

    async fn problem(&self, bot: &PluginBot) -> String {
        eventually("the problem shows", async || self.app(bot).await.connection_error).await
    }

    async fn installer(&self, bot: &PluginBot) -> Option<String> {
        let installer = query_scalar("SELECT installer_user_id FROM slack_apps WHERE bot_id = $1");
        installer.bind(bot.id).fetch_one(&self.db).await.unwrap()
    }

    async fn forget_installers(&self) {
        query("UPDATE slack_apps SET installer_user_id = NULL").execute(&self.db).await.unwrap();
    }

    fn know_bots(&self, bots: &[&PluginBot]) {
        let bots: Vec<_> = bots.iter().map(|&bot| bot.clone()).collect();
        self.program.core.respond("plugin-api/bots/find", move |asked| {
            let bot = bots.iter().find(|bot| asked["bot_id"] == json!(bot.id));
            (StatusCode::OK, json!(bot))
        });
    }

    async fn all_delivered(&self) {
        eventually("nothing waits", async || (self.waiting().await == 0).then_some(())).await;
    }
}

fn keep(kept: &Mutex<Store>, events: Vec<PluginEvent>) -> Kept {
    let mut kept = kept.lock().unwrap();
    kept.deliveries += 1;

    if kept.holding {
        return Kept::Unanswered;
    }

    let keys: Vec<_> = events
        .iter()
        .map(|event| {
            let key = event.key.clone().unwrap();
            assert!(key.starts_with(&format!("{}:", event.event_type)));
            key
        })
        .collect();

    if keys.iter().any(|key| kept.refused.contains(key)) {
        return Kept::Refused;
    }

    kept.keys.extend(keys);

    for event in events {
        match &*event.event_type {
            SlackAppDisconnected::NAME => kept.disconnections.push(event),
            SlackDisconnectionNoticeRequested::NAME => kept.notices.push(event),
            _ => {}
        }
    }

    Kept::Stored
}

async fn eventually<T>(what: &str, mut check: impl AsyncFnMut() -> Option<T>) -> T {
    let waited = tokio::time::timeout(PATIENCE, async {
        loop {
            if let Some(found) = check().await {
                return found;
            }
            sleep(Duration::from_millis(20)).await;
        }
    });
    waited.await.unwrap_or_else(|_| panic!("waited too long until {what}"))
}

fn bot_token(app_id: &str) -> String {
    format!("xoxb-{app_id}")
}

fn app_token(app_id: &str) -> String {
    format!("xapp-{app_id}")
}

fn key(ts: &str) -> String {
    format!("{}:{TEAM}:C1:{ts}", SlackMessageReceived::NAME)
}

fn keys(moments: &[&str]) -> BTreeSet<String> {
    moments.iter().map(|ts| key(ts)).collect()
}

#[tokio::test]
async fn an_envelope_is_acknowledged_only_once_it_is_stored() {
    let office = Office::open().await;
    office.install(SCOUT).await;
    office.kept.lock().unwrap().holding = true;
    office.listen().await;
    let connection = office.slack.connected(SCOUT, 1).await;

    let mut lock = office.db.begin().await.unwrap();
    query("LOCK TABLE slack_received_events IN EXCLUSIVE MODE").execute(&mut *lock).await.unwrap();
    office.slack.say(connection, "E1", "1.1");
    sleep(A_WHILE).await;
    assert_eq!(office.slack.acknowledged(connection, "E1"), 0);

    lock.commit().await.unwrap();
    office.slack.wait_for(connection, "E1").await;
    assert_eq!(office.waiting().await, 1);
    eventually("Core is asked", async || (office.kept.lock().unwrap().deliveries > 0).then_some(())).await;
    sleep(A_WHILE).await;
    assert_eq!(office.waiting().await, 1);

    office.kept.lock().unwrap().holding = false;
    office.listen().await;
    assert_eq!(office.stored(1).await, keys(&["1.1"]));
    office.all_delivered().await;
}

#[tokio::test]
async fn a_message_is_stored_once_however_often_it_arrives() {
    let office = Office::open().await;
    office.install(SCOUT).await;
    office.install(MARLOWE).await;
    office.kept.lock().unwrap().holding = true;
    office.listen().await;
    let scout = office.slack.connected(SCOUT, 1).await;
    let marlowe = office.slack.connected(MARLOWE, 1).await;

    office.slack.say(scout, "E1", "1.1");
    office.slack.say(marlowe, "E2", "1.1");
    office.slack.say(scout, "E1", "1.1");
    office.slack.say(scout, "E3", "1.2");
    office.slack.wait_for(marlowe, "E2").await;
    office.slack.wait_for(scout, "E3").await;
    assert_eq!(office.slack.acknowledged(scout, "E1"), 2);
    assert_eq!(office.waiting().await, 2);

    office.kept.lock().unwrap().holding = false;
    office.listen().await;
    office.all_delivered().await;
    let mut delivered = office.kept.lock().unwrap().keys.clone();
    delivered.sort();
    assert_eq!(delivered, [key("1.1"), key("1.2")]);
}

#[tokio::test]
async fn an_event_core_refuses_holds_up_no_other() {
    let office = Office::open().await;
    office.install(SCOUT).await;
    office.kept.lock().unwrap().refused.insert(key("1.2"));
    office.listen().await;
    let connection = office.slack.connected(SCOUT, 1).await;

    for (envelope, ts) in [("E1", "1.1"), ("E2", "1.2"), ("E3", "1.3")] {
        office.slack.say(connection, envelope, ts);
    }

    assert_eq!(office.stored(2).await, keys(&["1.1", "1.3"]));
    office.all_delivered().await;
    assert_eq!(office.slack.connections(SCOUT).len(), 1);
}

#[tokio::test]
async fn a_refresh_leaves_no_gap() {
    let office = Office::open().await;
    office.install(SCOUT).await;
    office.listen().await;
    let first = office.slack.connected(SCOUT, 1).await;

    office.slack.send(first, json!({ "type": "disconnect", "reason": "warning" }));
    office.slack.say(first, "E1", "1.1");
    let second = office.slack.connected(SCOUT, 2).await;
    office.slack.say(first, "E2", "1.2");
    office.slack.say(second, "E3", "1.3");

    office.slack.wait_for(first, "E1").await;
    office.slack.wait_for(first, "E2").await;
    office.slack.wait_for(second, "E3").await;
    assert_eq!(office.stored(3).await, keys(&["1.1", "1.2", "1.3"]));
}

#[tokio::test]
async fn an_app_that_fails_leaves_the_others_alone() {
    let office = Office::open().await;
    let scout = office.install(SCOUT).await;
    let marlowe = office.install(MARLOWE).await;
    office.slack.refuse(SCOUT, "invalid_auth");
    office.listen().await;

    let connection = office.slack.connected(MARLOWE, 1).await;
    let error = eventually("the problem shows", async || office.app(&scout).await.connection_error).await;
    assert_eq!(error, "Slack rejected the app token.");
    office.slack.say(connection, "E1", "1.1");
    assert_eq!(office.stored(1).await, keys(&["1.1"]));

    let marlowe = office.app(&marlowe).await;
    assert!(marlowe.connected_at.is_some() && marlowe.connection_error.is_none());
}

#[tokio::test]
async fn a_new_app_connects_once_its_bot_token_is_pasted() {
    let office = Office::open().await;
    office.slack.know_app(SCOUT);
    let bot = plugin_bot("scout");
    office.program.core.answer("plugin-api/bots/describe", profile(&bot));
    queries::create_pending_app(&office.db, bot.id, office.workspace_id).await.unwrap();
    office.listen().await;

    let slack_app_id = office.app(&bot).await.id;
    let request = SlackAppRequested { bot_id: bot.id, team_id: TEAM.to_owned(), slack_app_id, reply: None };
    office.program.hook("create_app", request.event().unwrap()).await.unwrap();
    let (method, manifest) = office.slack.manifests().remove(0);
    assert_eq!(method, "apps.manifest.create");
    assert_eq!(manifest["settings"]["socket_mode_enabled"], true);
    assert!(manifest["settings"]["event_subscriptions"].get("request_url").is_none());
    assert!(manifest["oauth_config"].get("redirect_urls").is_none());
    assert_eq!(office.app(&bot).await.status, SlackAppStatus::Created);

    let (status, app) = office.paste(&bot, "bot_token", &bot_token(SCOUT)).await;
    assert_eq!((status, &app["status"]), (StatusCode::OK, &json!("installed")));
    assert_eq!(office.program.emitted()[0].event_type, SlackAppInstalled::NAME);
    office.slack.connected(SCOUT, 1).await;
    assert_eq!(office.installer(&bot).await.as_deref(), Some(INSTALLER));
}

#[tokio::test]
async fn a_bot_token_that_is_wrong_or_foreign_is_refused() {
    let office = Office::open().await;
    let bot = office.create(SCOUT).await;
    office.slack.know_app(MARLOWE);
    let elsewhere = json!({ "team_id": "T2", "user_id": "U2", "bot_id": "B2" });
    office.slack.know("xoxb-elsewhere", SCOUT, elsewhere);
    office.slack.know("xoxb-narrow", SCOUT, json!({ "team_id": TEAM, "user_id": "U3", "bot_id": "B3" }));
    let narrow = BOT_SCOPES[1..].join(",");
    office.slack.workplace.lock().unwrap().tokens.get_mut("xoxb-narrow").unwrap().scopes = narrow;

    for (token, reason) in [
        ("xoxb-unknown", "Slack rejected the bot token."),
        ("xoxb-elsewhere", "another Slack workspace"),
        ("xoxb-narrow", "app_mentions:read"),
        (&*bot_token(MARLOWE), "another Slack app"),
    ] {
        let (status, body) = office.paste(&bot, "bot_token", token).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(body.to_string().contains(reason), "{body}");
    }

    let (status, _) = office.paste(&bot, "bot_token", &app_token(SCOUT)).await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(office.app(&bot).await.bot_token_sealed.is_none());
    assert!(office.program.emitted().is_empty());
}

#[tokio::test]
async fn a_foreign_app_token_is_refused() {
    let office = Office::open().await;
    let bot = office.install_with_webhook(SCOUT).await;
    office.slack.know_app(MARLOWE);

    let (status, _) = office.paste(&bot, "app_token", &app_token(MARLOWE)).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(office.app(&bot).await.app_token_sealed.is_none());

    let marlowe = sealed(&app_token(MARLOWE));
    queries::update_app_token(&office.db, office.app(&bot).await.id, &marlowe).await.unwrap();
    query("UPDATE slack_apps SET socket_mode = true").execute(&office.db).await.unwrap();
    office.listen().await;
    let error = eventually("the token is refused", async || office.app(&bot).await.connection_error).await;
    assert_eq!(error, "that app token belongs to another Slack app");
    assert!(office.app(&bot).await.app_token_sealed.is_none());
}

#[tokio::test]
async fn an_app_with_a_webhook_moves_once_it_has_an_app_token() {
    let office = Office::open().await;
    let bot = office.install_with_webhook(SCOUT).await;
    office.program.core.answer("plugin-api/bots/describe", profile(&bot));
    office.program.core.answer("plugin-api/subscriptions/ensure", Value::Null);
    office.listen().await;

    let started = PluginEvent { event_type: "tanuki.started".to_owned(), ..PluginEvent::default() };
    assert!(office.program.hook("sync_apps", started).await.unwrap().is_empty());
    assert!(office.slack.manifests().is_empty());
    assert!(office.slack.connections(SCOUT).is_empty());
    let app = office.app(&bot).await;
    assert!(app.needs_app_token() && app.is_unreachable());

    let (status, app) = office.paste(&bot, "app_token", &app_token(SCOUT)).await;
    assert_eq!((status, &app["needs_app_token"]), (StatusCode::OK, &json!(false)));
    let mut emitted = office.program.emitted();
    let request = emitted.remove(0);
    assert_eq!(request.event_type, SlackAppSwitchRequested::NAME);

    office.program.hook("switch_app", request).await.unwrap();
    let (method, manifest) = office.slack.manifests().remove(0);
    assert_eq!(method, "apps.manifest.update");
    assert_eq!(manifest["settings"]["socket_mode_enabled"], true);

    let connection = office.slack.connected(SCOUT, 1).await;
    office.slack.say(connection, "E1", "1.1");
    assert_eq!(office.stored(1).await, keys(&["1.1"]));
    assert_eq!(office.app(&bot).await.status, SlackAppStatus::Installed);
}

#[tokio::test]
async fn a_switch_waits_for_its_app_token() {
    let office = Office::open().await;
    let bot = office.install_with_webhook(SCOUT).await;
    office.program.core.answer("plugin-api/bots/describe", profile(&bot));
    let id = office.app(&bot).await.id;
    let request = SlackAppSwitchRequested { bot_id: bot.id, team_id: TEAM.to_owned(), slack_app_id: id };

    let early = office.program.hook("switch_app", request.event().unwrap()).await.unwrap_err();
    assert!(!early.permanent);
    assert!(office.slack.manifests().is_empty());

    queries::update_app_token(&office.db, id, &sealed(&app_token(SCOUT))).await.unwrap();
    assert!(office.app(&bot).await.is_unreachable());
    office.program.hook("switch_app", request.event().unwrap()).await.unwrap();
    assert_eq!(office.slack.manifests().len(), 1);
    assert!(!office.app(&bot).await.is_unreachable());
}

#[tokio::test]
async fn a_switch_slack_refuses_shows_why() {
    let office = Office::open().await;
    let bot = office.install_with_webhook(SCOUT).await;
    office.program.core.answer("plugin-api/bots/describe", profile(&bot));
    office.slack.refuse("apps.manifest.update", "invalid_auth");
    office.paste(&bot, "app_token", &app_token(SCOUT)).await;

    office.program.hook("switch_app", office.program.emitted().remove(0)).await.unwrap();
    let app = office.app(&bot).await;
    let error = "Socket Mode isn't on yet. Slack rejected the workspace grant.";
    assert_eq!(app.connection_error.as_deref(), Some(error));
    assert!(app.needs_person() && !app.socket_mode);
}

#[tokio::test]
async fn a_failed_switch_leaves_a_connected_app_alone() {
    let office = Office::open().await;
    let bot = office.install(SCOUT).await;
    office.program.core.answer("plugin-api/bots/describe", profile(&bot));
    office.listen().await;
    eventually("the app connects", async || office.app(&bot).await.connected_at).await;
    office.slack.refuse("apps.manifest.update", "invalid_auth");

    let slack_app_id = office.app(&bot).await.id;
    let request = SlackAppSwitchRequested { bot_id: bot.id, team_id: TEAM.to_owned(), slack_app_id };
    office.program.hook("switch_app", request.event().unwrap()).await.unwrap();
    let app = office.app(&bot).await;
    assert!(app.connected_at.is_some() && !app.is_unreachable() && app.needs_person_since.is_none());
}

#[tokio::test]
async fn an_app_that_waits_for_its_switch_is_not_reported() {
    let office = Office::open().await;
    let bot = office.install_with_webhook(SCOUT).await;
    office.paste(&bot, "app_token", &app_token(SCOUT)).await;
    office.listen().await;
    office.look().await;
    office.let_time_pass().await;
    assert!(office.disconnections().await.is_empty());
}

#[tokio::test]
async fn an_app_that_needs_someone_is_reported_once() {
    let office = Office::open().await;
    let bot = office.install(SCOUT).await;
    office.know_bots(&[&bot]);
    office.listen().await;
    let connection = office.slack.connected(SCOUT, 1).await;
    office.slack.refuse(SCOUT, "token_revoked");
    office.slack.send(connection, json!({ "type": "disconnect", "reason": "link_disabled" }));
    office.problem(&bot).await;
    office.look().await;
    assert!(office.disconnections().await.is_empty());

    for _ in 0..3 {
        office.let_time_pass().await;
    }
    office.listen().await;
    office.let_time_pass().await;
    office.reported(1).await;
    office.post_notices().await;
    assert_eq!(office.slack.posts().len(), 1);
    assert_eq!(office.slack.posts()[0].1["channel"], INSTALLER);

    office.slack.accept();
    office.listen().await;
    let connection = office.slack.connected(SCOUT, 2).await;
    eventually("the app connects", async || office.app(&bot).await.connected_at).await;
    office.look().await;
    assert!(office.app(&bot).await.needs_person_since.is_some());
    office.let_time_pass().await;
    office.needing_someone(0).await;

    office.slack.refuse(SCOUT, "token_revoked");
    office.slack.send(connection, json!({ "type": "disconnect", "reason": "link_disabled" }));
    office.problem(&bot).await;
    office.let_time_pass().await;
    office.reported(2).await;
}

#[tokio::test]
async fn an_outage_of_slack_tells_nobody() {
    for error in ["internal_error", "ratelimited", "not_authed"] {
        let office = Office::open().await;
        let bot = office.install(SCOUT).await;
        office.slack.refuse(SCOUT, error);
        office.listen().await;
        office.problem(&bot).await;
        office.look().await;
        office.let_time_pass().await;
        assert!(office.app(&bot).await.needs_person_since.is_none(), "{error}");
        assert!(office.disconnections().await.is_empty(), "{error}");
    }
}

#[tokio::test]
async fn an_app_that_recovers_before_the_message_is_left_out() {
    let office = Office::open().await;
    let bot = office.install(SCOUT).await;
    office.know_bots(&[&bot]);
    office.slack.refuse(SCOUT, "invalid_auth");
    office.listen().await;
    office.problem(&bot).await;
    office.let_time_pass().await;
    office.reported(1).await;

    office.slack.accept();
    eventually("the app connects", async || office.app(&bot).await.connected_at).await;
    office.post_notices().await;
    assert!(office.slack.posts().is_empty());
}

#[tokio::test]
async fn bots_of_a_workspace_share_one_message() {
    let office = Office::open().await;
    let scout = office.install(SCOUT).await;
    let marlowe = office.install_with_webhook(MARLOWE).await;
    let vance = office.install("AVANCE").await;
    office.forget_installers().await;
    office.know_bots(&[&scout, &marlowe, &vance]);
    office.slack.refuse("AVANCE", "invalid_auth");
    office.listen().await;
    office.problem(&vance).await;
    office.needing_someone(3).await;
    office.let_time_pass().await;
    office.reported(3).await;

    office.post_notices().await;
    let posts = office.slack.posts();
    assert_eq!(posts.len(), 1);
    assert_eq!(posts[0].1["channel"], ADDED_BY);
    let text = posts[0].1.to_string();

    for part in [
        format!("{} and {} can't read messages in Slack", scout.display_name, marlowe.display_name),
        format!("{} can't read messages in Slack: Slack rejected the app token.", vance.display_name),
        "Someone who can edit the bot can fix this in Tanuki's dashboard".to_owned(),
    ] {
        assert!(text.contains(&part), "{text}");
    }
}

#[tokio::test]
async fn each_person_hears_only_about_their_own_apps() {
    let office = Office::open().await;
    let scout = office.install(SCOUT).await;
    let marlowe = office.install_with_webhook(MARLOWE).await;
    office.know_bots(&[&scout, &marlowe]);
    query("UPDATE slack_apps SET installer_user_id = NULL WHERE bot_id = $1")
        .bind(scout.id)
        .execute(&office.db)
        .await
        .unwrap();
    office.listen().await;
    office.needing_someone(2).await;
    office.let_time_pass().await;
    office.reported(2).await;

    office.post_notices().await;
    let posts = office.slack.posts();
    let told: BTreeSet<_> = posts.iter().map(|(_, post)| post["channel"].as_str()).collect();
    assert_eq!((posts.len(), told), (2, BTreeSet::from([Some(ADDED_BY), Some(INSTALLER)])));
}

#[tokio::test]
async fn a_dead_bot_token_is_erased_and_another_bot_says_so() {
    let office = Office::open().await;
    let scout = office.install(SCOUT).await;
    let marlowe = office.install(MARLOWE).await;
    office.know_bots(&[&scout, &marlowe]);
    office.slack.refuse(&bot_token(SCOUT), "account_inactive");
    office.listen().await;

    let app = eventually("the app is uninstalled", async || {
        Some(office.app(&scout).await).filter(|app| app.status == SlackAppStatus::Created)
    })
    .await;
    assert!(app.bot_token_sealed.is_none() && app.is_unreachable());
    assert!(office.slack.connections(SCOUT).is_empty());

    office.let_time_pass().await;
    office.reported(1).await;
    office.post_notices().await;
    let (token, post) = office.slack.posts().remove(0);
    assert_eq!(token, bot_token(MARLOWE));
    assert!(post.to_string().contains(&format!("{} can't read", scout.display_name)), "{post}");

    office.slack.accept();
    office.paste(&scout, "bot_token", &bot_token(SCOUT)).await;
    let app = office.app(&scout).await;
    assert!(!app.is_unreachable() && app.needs_person_since.is_none());
}

#[tokio::test]
async fn a_bot_token_slack_only_doubts_is_kept() {
    let office = Office::open().await;
    let scout = office.install(SCOUT).await;
    let marlowe = office.install(MARLOWE).await;
    office.slack.refuse(&bot_token(SCOUT), "invalid_auth");
    office.slack.refuse(&bot_token(MARLOWE), "not_authed");
    office.listen().await;

    assert_eq!(office.problem(&scout).await, "Slack rejected the bot token.");
    office.slack.connected(MARLOWE, 1).await;
    let (scout, marlowe) = (office.app(&scout).await, office.app(&marlowe).await);
    assert!(scout.needs_person() && scout.bot_token_sealed.is_some());
    assert!(marlowe.bot_token_sealed.is_some() && marlowe.connection_error.is_none());
    assert_eq!(scout.status, SlackAppStatus::Installed);
}

#[tokio::test]
async fn a_guest_is_not_recorded_as_the_installer() {
    let office = Office::open().await;
    let bot = office.install(SCOUT).await;
    office.slack.workplace.lock().unwrap().guests = true;
    office.paste(&bot, "bot_token", &bot_token(SCOUT)).await;
    assert_eq!(office.installer(&bot).await, None);
}

fn profile(bot: &PluginBot) -> Value {
    let mut profile = json!(bot);
    profile["description"] = "Scouts ahead".into();
    profile["avatar"] = json!({ "color": "blue" });
    profile
}
