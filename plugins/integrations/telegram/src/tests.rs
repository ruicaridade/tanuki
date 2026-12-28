use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router, serve};
use chrono::{TimeDelta, Utc};
use serde_json::{Map, Value, json};
use sqlx::PgPool;
use tanuki_plugin::protocol::{ConnectionVersion, PluginEvent};
use tanuki_testing::Database;
use tanuki_testing::program::{OpenListener, Program};
use tokio::net::TcpListener;
use tokio::time::{Instant, sleep, timeout};
use uuid::Uuid;

use crate::accounts::digest;
use crate::api::TelegramApi;
use crate::events::{
    Event, TelegramBotConnected, TelegramBotRefused, TelegramLinkRequested, TelegramMessageReceived,
};
use crate::models::{Account, ConnectedBot};
use crate::poller::Pace;
use crate::{Telegram, queries};

const PATIENCE: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_millis(10);
const A_WHILE: Duration = Duration::from_millis(400);
const PERSON: i64 = 7;
const FIRST: &str = "11111:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
const SECOND: &str = "22222:BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB";
const PACE: Pace = Pace {
    poll: Duration::from_secs(1),
    undisturbed: Duration::from_millis(800),
    shortest_wait: Duration::from_millis(20),
    longest_wait: Duration::from_millis(150),
    list_again: Duration::from_secs(600),
};

#[derive(Default)]
struct Chat {
    unread: Vec<Value>,
    last_update: i64,
    has_webhook: bool,
    has_other_poller: bool,
    is_revoked: bool,
    retry_after: Option<u64>,
    polls: Vec<(Instant, Value)>,
}

struct Service {
    chats: Mutex<HashMap<String, Chat>>,
}

type Answer = (StatusCode, Json<Value>);

fn refuse(status: StatusCode, parameters: Value) -> Option<Answer> {
    let refused = json!({ "ok": false, "error_code": status.as_u16(), "parameters": parameters });
    Some((status, Json(refused)))
}

fn accept(result: Value) -> Answer {
    (StatusCode::OK, Json(json!({ "ok": true, "result": result })))
}

impl Service {
    fn chat<T>(&self, token: &str, look: impl FnOnce(&mut Chat) -> T) -> T {
        look(self.chats.lock().unwrap().entry(token.to_owned()).or_default())
    }

    fn unread(&self, token: &str) -> usize {
        self.chat(token, |chat| chat.unread.len())
    }

    fn polls(&self, token: &str) -> usize {
        self.chat(token, |chat| chat.polls.len())
    }

    fn update(&self, token: &str, message: Value) {
        self.chat(token, |chat| {
            chat.last_update += 1;
            chat.unread.push(json!({ "update_id": chat.last_update, "message": message }));
        });
    }

    fn write(&self, token: &str, message_id: i64, text: &str) {
        let person = json!({ "id": PERSON, "is_bot": false, "first_name": "Ada" });
        let chat = json!({ "id": PERSON, "type": "private" });
        let date = Utc::now().timestamp();
        self.update(
            token,
            json!({ "message_id": message_id, "date": date, "from": person, "chat": chat, "text": text }),
        );
    }

    fn poll(&self, token: &str, asked: &Value) -> Option<Answer> {
        self.chat(token, |chat| {
            if let Some(seconds) = chat.retry_after {
                return refuse(StatusCode::TOO_MANY_REQUESTS, json!({ "retry_after": seconds }));
            }
            if chat.has_webhook || chat.has_other_poller {
                return refuse(StatusCode::CONFLICT, json!({}));
            }

            let offset = asked["offset"].as_i64().unwrap_or_default();
            chat.unread.retain(|update| update["update_id"].as_i64().unwrap() >= offset);
            (!chat.unread.is_empty()).then(|| accept(json!(chat.unread)))
        })
    }

    async fn answer(&self, token: &str, method: &str, asked: Value) -> Answer {
        if self.chat(token, |chat| chat.is_revoked) {
            return refuse(StatusCode::UNAUTHORIZED, json!({})).unwrap();
        }

        match method {
            "getMe" => {
                let id: i64 = token.split(':').next().unwrap().parse().unwrap();
                accept(json!({ "id": id, "username": format!("bot{id}") }))
            }
            "deleteWebhook" => {
                assert_eq!(asked["drop_pending_updates"], json!(false));
                self.chat(token, |chat| chat.has_webhook = false);
                accept(json!(true))
            }
            "getUpdates" => {
                assert_eq!(asked["allowed_updates"], json!(["message"]));
                self.chat(token, |chat| chat.polls.push((Instant::now(), asked.clone())));
                let end = Instant::now() + Duration::from_secs(asked["timeout"].as_u64().unwrap());

                loop {
                    if let Some(answer) = self.poll(token, &asked) {
                        return answer;
                    }
                    if Instant::now() >= end {
                        return accept(json!([]));
                    }

                    sleep(PAUSE).await;
                }
            }
            method => panic!("Telegram wasn't expected to be asked for {method}"),
        }
    }
}

type Assigned = Arc<Mutex<HashMap<Uuid, (ConnectionVersion, String)>>>;

struct Office {
    service: Arc<Service>,
    program: Program,
    db: PgPool,
    assigned: Assigned,
}

impl Office {
    async fn open() -> Self {
        Self::paced(PACE).await
    }

    async fn paced(pace: Pace) -> Self {
        let service = Arc::new(Service { chats: Mutex::default() });
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let answer = async |State(service): State<Arc<Service>>,
                            Path((bot, method)): Path<(String, String)>,
                            Json(asked): Json<Value>| {
            service.answer(bot.strip_prefix("bot").unwrap(), &method, asked).await
        };
        let router = Router::new().route("/{bot}/{method}", post(answer)).with_state(service.clone());
        tokio::spawn(async move { serve(listener, router).await.unwrap() });

        let db = Database::migrated(concat!(env!("CARGO_MANIFEST_DIR"), "/migrations")).await;
        let account = Account {
            telegram_id: PERSON,
            user_id: Uuid::now_v7(),
            name: "Ada".to_owned(),
            linked_at: Utc::now(),
        };
        queries::update_account(&db, &account).await.unwrap();

        let telegram = Telegram::with(TelegramApi::new(address).unwrap(), db.clone(), pace);
        let program = Program::start(telegram).await;
        let assigned = Assigned::default();
        let known = assigned.clone();
        program.core.respond("plugin-api/connections/assignments", move |_| {
            let known = known.lock().unwrap();
            let list = known
                .values()
                .map(|(binding, _)| json!({ "binding": binding, "settings": {}, "bot_settings": {} }));
            (StatusCode::OK, list.collect())
        });
        let known = assigned.clone();
        program.core.respond("plugin-api/connections/of-bot", move |asked| {
            let bot_id: Uuid = serde_json::from_value(asked["bot_id"].clone()).unwrap();
            let known = known.lock().unwrap();
            let connection = known.get(&bot_id).map(|(binding, token)| {
                let credential = json!({ "bot_token": token });
                let id = binding.connection_id;
                json!({ "id": id, "name": "telegram", "credential": credential, "settings": {}, "bot_settings": {} })
            });
            (StatusCode::OK, connection.unwrap_or_default())
        });
        program.core.answer("plugin-api/subscriptions/ensure", Value::Null);
        program.core.answer("plugin-api/events/find", Value::Null);
        Self { service, program, db, assigned }
    }

    fn assign(&self, token: &str) -> Uuid {
        let bot_id = Uuid::now_v7();
        self.reassign(bot_id, token);
        bot_id
    }

    fn reassign(&self, bot_id: Uuid, token: &str) {
        let (id, now) = (Uuid::now_v7(), Utc::now());
        let binding =
            ConnectionVersion { bot_id, connection_id: id, id, updated_at: now, connection_updated_at: now };
        self.assigned.lock().unwrap().insert(bot_id, (binding, token.to_owned()));
    }

    fn unassign(&self, bot_id: Uuid) {
        self.assigned.lock().unwrap().remove(&bot_id);
    }

    async fn hook(&self, hook: &str, bot_id: Uuid) {
        let data = Map::from_iter([("bot_id".to_owned(), json!(bot_id))]);
        let events = self.program.hook(hook, PluginEvent { data, ..PluginEvent::default() }).await.unwrap();
        assert!(events.is_empty());
    }

    async fn bot(&self, bot_id: Uuid) -> Option<ConnectedBot> {
        queries::find_bot(&self.db, bot_id).await.unwrap()
    }

    async fn problem(&self, bot_id: Uuid) -> Option<String> {
        self.bot(bot_id).await.and_then(|bot| bot.problem)
    }

    async fn is_working(&self, bot_id: Uuid) -> bool {
        self.bot(bot_id).await.is_some_and(|bot| bot.telegram_id.is_some() && bot.problem.is_none())
    }

    fn count_emitted<T: Event>(&self) -> usize {
        self.program.emitted().iter().filter(|event| event.event_type == T::NAME).count()
    }
}

fn texts(events: &[PluginEvent]) -> Vec<&str> {
    events.iter().map(|event| event.data["text"].as_str().unwrap()).collect()
}

async fn next(listener: &mut OpenListener<'_>) -> (u64, Vec<PluginEvent>) {
    timeout(PATIENCE, listener.batch()).await.expect("no message arrived")
}

async fn until(happened: impl AsyncFn() -> bool) {
    let waited = async {
        while !happened().await {
            sleep(PAUSE).await;
        }
    };
    timeout(PATIENCE, waited).await.expect("it never happened");
}

#[tokio::test]
async fn telegram_forgets_messages_only_after_they_are_stored() {
    let office = Office::open().await;
    office.assign(FIRST);
    office.service.write(FIRST, 1, "one");
    office.service.write(FIRST, 2, "two");
    let mut listener = office.program.listen().await;

    let (batch, events) = next(&mut listener).await;
    assert_eq!(texts(&events), ["one", "two"]);
    sleep(A_WHILE).await;
    assert_eq!((office.service.unread(FIRST), office.service.polls(FIRST)), (2, 1));

    listener.confirm(batch).await;
    until(async || office.service.unread(FIRST) == 0).await;
}

#[tokio::test]
async fn messages_come_again_after_a_lost_confirmation() {
    let office = Office::open().await;
    office.assign(FIRST);
    office.service.write(FIRST, 1, "one");

    let mut lost = office.program.listen().await;
    let (_, first) = next(&mut lost).await;
    drop(lost);

    let mut listener = office.program.listen().await;
    let (batch, again) = next(&mut listener).await;
    assert_eq!(first[0].key, again[0].key);
    assert_eq!(first[0].event_type, TelegramMessageReceived::NAME);
    listener.confirm(batch).await;
    until(async || office.service.unread(FIRST) == 0).await;
}

#[tokio::test]
async fn an_update_that_can_never_be_stored_is_skipped_alone() {
    let office = Office::open().await;
    office.assign(FIRST);
    office.service.write(FIRST, 1, "one");
    office.service.update(FIRST, json!({ "message_id": "unreadable" }));
    office.service.write(FIRST, 2, "poison");
    office.service.write(FIRST, 3, "three");
    let mut listener = office.program.listen().await;

    let (batch, events) = next(&mut listener).await;
    assert_eq!(texts(&events), ["one", "poison", "three"]);
    listener.refuse(batch).await;

    for expected in ["one", "poison", "three"] {
        let (batch, events) = next(&mut listener).await;
        assert_eq!(texts(&events), [expected]);

        if expected == "poison" {
            listener.refuse(batch).await;
        } else {
            listener.confirm(batch).await;
        }
    }

    until(async || office.service.unread(FIRST) == 0).await;
    office.service.write(FIRST, 4, "four");
    assert_eq!(texts(&next(&mut listener).await.1), ["four"]);
}

#[tokio::test]
async fn a_webhook_of_an_earlier_release_is_removed_with_its_messages_kept() {
    let office = Office::open().await;
    let bot_id = office.assign(FIRST);
    office.service.write(FIRST, 1, "one");
    office.service.chat(FIRST, |chat| chat.has_webhook = true);
    let mut listener = office.program.listen().await;

    assert_eq!(texts(&next(&mut listener).await.1), ["one"]);
    assert!(!office.service.chat(FIRST, |chat| chat.has_webhook));
    assert!(office.is_working(bot_id).await);
    assert_eq!(office.count_emitted::<TelegramBotRefused>(), 0);
}

#[tokio::test]
async fn another_poller_is_named_as_the_problem_until_it_stops() {
    let office = Office::open().await;
    let bot_id = office.assign(FIRST);
    office.service.chat(FIRST, |chat| chat.has_other_poller = true);
    let _listener = office.program.listen().await;

    until(async || office.problem(bot_id).await.is_some()).await;
    assert!(
        office.problem(bot_id).await.unwrap().starts_with("another program receives this bot's messages")
    );
    let polls = office.service.polls(FIRST);
    sleep(PACE.longest_wait * 4).await;
    assert!((1..=5).contains(&(office.service.polls(FIRST) - polls)));
    assert_eq!(office.count_emitted::<TelegramBotRefused>(), 1);

    office.service.chat(FIRST, |chat| chat.has_other_poller = false);
    until(async || office.is_working(bot_id).await).await;
    assert_eq!(office.count_emitted::<TelegramBotConnected>(), 1);
}

#[tokio::test]
async fn news_about_a_bot_keeps_its_key_until_it_is_saved() {
    let office = Office::open().await;
    office.program.core.go_down("plugin-api/events/emit");
    let bot_id = office.assign(FIRST);
    let keys = |name: &str| -> Vec<_> {
        let emitted = office.program.emitted().into_iter();
        emitted.filter(|event| event.event_type == name).map(|event| event.key.unwrap()).collect()
    };

    let lost = office.program.listen().await;
    until(async || keys(TelegramBotConnected::NAME).len() > 1).await;
    drop(lost);
    let _listener = office.program.listen().await;
    office.program.core.answer("plugin-api/events/emit", Value::Null);
    until(async || office.is_working(bot_id).await).await;

    office.program.core.go_down("plugin-api/events/emit");
    office.service.chat(FIRST, |chat| chat.has_other_poller = true);
    until(async || keys(TelegramBotRefused::NAME).len() > 1).await;
    office.program.core.answer("plugin-api/events/emit", Value::Null);
    until(async || office.problem(bot_id).await.is_some()).await;

    office.service.chat(FIRST, |chat| chat.has_other_poller = false);
    until(async || office.is_working(bot_id).await).await;
    let first = keys(TelegramBotRefused::NAME);
    office.service.chat(FIRST, |chat| chat.has_other_poller = true);
    until(async || keys(TelegramBotRefused::NAME).len() > first.len()).await;

    let connected = keys(TelegramBotConnected::NAME);
    assert!(connected.iter().all(|key| *key == connected[0]));
    assert!(first.iter().all(|key| *key == first[0]));
    assert_ne!(keys(TelegramBotRefused::NAME).last(), first.last());
}

#[tokio::test]
async fn a_new_token_replaces_the_old_one_and_a_removed_bot_is_left_alone() {
    let office = Office::open().await;
    let bot_id = office.assign(FIRST);
    let mut listener = office.program.listen().await;
    until(async || office.service.polls(FIRST) > 1).await;

    office.reassign(bot_id, SECOND);
    office.hook("renew_webhooks", bot_id).await;
    office.service.write(SECOND, 1, "one");
    let (batch, events) = next(&mut listener).await;
    listener.confirm(batch).await;
    assert_eq!(texts(&events), ["one"]);
    let polls = office.service.polls(FIRST);
    until(async || office.bot(bot_id).await.unwrap().telegram_id == Some(22222)).await;

    office.unassign(bot_id);
    office.hook("forget_connection", bot_id).await;
    until(async || office.bot(bot_id).await.is_none()).await;
    sleep(A_WHILE).await;
    let ended = office.service.polls(SECOND);
    sleep(PACE.poll * 2).await;
    assert_eq!((office.service.polls(FIRST), office.service.polls(SECOND)), (polls, ended));
    assert!(office.bot(bot_id).await.is_none());
}

#[tokio::test]
async fn changes_are_noticed_without_a_hook() {
    let office = Office::paced(Pace { list_again: A_WHILE, ..PACE }).await;
    let mut listener = office.program.listen().await;
    let bot_id = office.assign(FIRST);
    office.service.write(FIRST, 1, "one");
    assert_eq!(texts(&next(&mut listener).await.1), ["one"]);

    office.unassign(bot_id);
    until(async || office.bot(bot_id).await.is_none()).await;
}

#[tokio::test]
async fn a_revoked_token_shows_its_problem_and_disturbs_nobody() {
    let office = Office::open().await;
    let (bad, good) = (office.assign(FIRST), office.assign(SECOND));
    office.service.chat(FIRST, |chat| chat.is_revoked = true);
    let mut listener = office.program.listen().await;

    until(async || office.problem(bad).await.is_some_and(|problem| problem.contains("401"))).await;
    assert!(office.bot(bad).await.unwrap().username.is_none());

    for message_id in 1..=3 {
        office.service.write(SECOND, message_id, "hello");
        let (batch, _) = next(&mut listener).await;
        listener.confirm(batch).await;
    }

    assert!(office.is_working(good).await);
    assert_eq!(office.count_emitted::<TelegramBotRefused>(), 1);

    office.service.chat(FIRST, |chat| chat.is_revoked = false);
    until(async || office.is_working(bad).await).await;
}

#[tokio::test]
async fn a_token_serves_one_bot_and_passes_to_the_next() {
    let office = Office::open().await;
    let first = office.assign(FIRST);
    let _listener = office.program.listen().await;
    until(async || office.is_working(first).await).await;

    let second = office.assign(FIRST);
    office.hook("request_webhook", second).await;
    until(async || office.problem(second).await.is_some_and(|problem| problem.contains("already uses")))
        .await;
    assert!(office.is_working(first).await);

    office.unassign(first);
    office.hook("forget_connection", first).await;
    until(async || office.is_working(second).await).await;
}

#[tokio::test]
async fn telegram_decides_how_long_to_wait() {
    let office = Office::open().await;
    office.assign(FIRST);
    office.service.chat(FIRST, |chat| chat.retry_after = Some(1));
    let _listener = office.program.listen().await;
    until(async || office.service.polls(FIRST) == 3).await;

    let polls: Vec<_> = office.service.chat(FIRST, |chat| chat.polls.iter().map(|(at, _)| *at).collect());
    assert!(polls.windows(2).all(|pair| pair[1] - pair[0] >= Duration::from_secs(1)));
}

#[tokio::test]
async fn a_link_that_arrives_twice_is_no_message() {
    let office = Office::open().await;
    office.assign(FIRST);
    let expires_at = Utc::now() + TimeDelta::minutes(1);
    queries::update_link(&office.db, Uuid::now_v7(), &digest("code"), expires_at).await.unwrap();
    office.service.write(FIRST, 1, "/start code");

    let mut lost = office.program.listen().await;
    let (_, events) = next(&mut lost).await;
    assert_eq!(events[0].event_type, TelegramLinkRequested::NAME);
    drop(lost);

    queries::delete_link(&office.db, &digest("code")).await.unwrap();
    let key = events[0].key.clone();
    let stored = json!({ "id": Uuid::now_v7(), "type": TelegramLinkRequested::NAME, "key": key, "occurred_at": Utc::now(), "data": {} });
    office.program.core.respond("plugin-api/events/find", move |asked| {
        (StatusCode::OK, if asked["key"] == stored["key"] { stored.clone() } else { Value::Null })
    });
    office.service.write(FIRST, 2, "hello");

    let mut listener = office.program.listen().await;
    let (batch, events) = next(&mut listener).await;
    assert_eq!(texts(&events), ["hello"]);
    listener.confirm(batch).await;
    until(async || office.service.unread(FIRST) == 0).await;
}

#[tokio::test]
async fn hooks_queued_by_an_earlier_release_still_succeed() {
    let office = Office::open().await;
    let hooks = [
        "refresh_webhooks",
        "request_webhook",
        "renew_webhooks",
        "forget_connection",
        "forget_bot",
        "connect_webhook",
    ];

    for hook in hooks {
        office.hook(hook, Uuid::now_v7()).await;
    }

    assert!(office.program.emitted().is_empty());
}
