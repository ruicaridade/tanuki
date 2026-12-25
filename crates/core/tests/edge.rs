use std::num::NonZeroU32;
use std::time::Duration;

use serde_json::{Value, json};
use tanuki::axum::body::{Body, to_bytes};
use tanuki::axum::http::request::Parts;
use tanuki::axum::http::{HeaderMap, Method, Request, StatusCode};
use tanuki::error::Unexpected;
use tanuki::prelude::*;
use tanuki::protocol::{HarnessResult, TurnUsage};
use tanuki::schema::identity::VerifiedIdentity;
use tanuki::settings::Settings;
use tanuki::turn::HarnessTurn;
use tanuki_core::{Running, Tanuki};
use tanuki_testing::rehearsal::say;
use tanuki_testing::{Database, Shutdown, scope, settings};
use tower::ServiceExt;

const ADMIN: &str = "admin@example.org";
const PERSON: &str = "person@example.org";
const CLIENT_TOKEN: &str = "a client token that nobody can guess";
const FREE: &str = "door:free";
const UNPRICED: &str = "door:unpriced";

#[plugin("door", roles(IdentitySource, Runtime))]
#[derive(Clone, Default)]
struct Door;

impl Plugin for Door {}

#[async_trait]
impl IdentitySource for Door {
    async fn identify(&self, _: &Scope, request: &Parts) -> Result<Option<VerifiedIdentity>> {
        let Some(email) = request.headers.get("x-email").and_then(|email| email.to_str().ok()) else {
            return Ok(None);
        };

        let badge = request.headers.get("x-badge").and_then(|badge| badge.to_str().ok()).unwrap_or(email);
        let identity = json!({ "plugin": "door", "external_id": badge, "email": email });
        Ok(Some(serde_json::from_value(identity)?))
    }
}

#[async_trait]
impl Runtime for Door {
    fn models(&self) -> Vec<ModelChoice> {
        let model = |name: &str| ModelChoice {
            model_id: name.to_owned(),
            name: name.to_owned(),
            summary: String::new(),
            best_for: String::new(),
            alternatives: Vec::new(),
            deprecated: false,
        };
        vec![model("free"), model("unpriced")]
    }

    async fn dispatch(&self, turn: &HarnessTurn) -> Result<HarnessResult> {
        let charge = turn.budget.reserve().await?.ok_or_else(|| Unexpected::new("nothing was charged"))?;
        let cost = (turn.context.bot.model_id == FREE).then(|| 1.into());
        turn.budget.settle(charge, cost).await?;

        turn.journal.resume(0);
        say(turn, "done").await?;

        let usage = TurnUsage { requests: 1, ..TurnUsage::default() };
        Ok(HarnessResult { output: "done".to_owned(), usage, messages: Vec::new(), state: Value::Null })
    }
}

struct Site {
    running: Running,
    _database: Database,
}

struct Answer {
    status: StatusCode,
    headers: HeaderMap,
    body: Vec<u8>,
}

impl Answer {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap()
    }

    fn header(&self, name: &str) -> &str {
        self.headers[name].to_str().unwrap()
    }
}

impl Site {
    async fn open(configure: impl Fn(&mut Settings)) -> Self {
        let database = Database::create().await;
        let tanuki = || {
            let mut settings = settings(&database.url);
            settings.admin_emails = vec![ADMIN.to_owned()];
            settings.default_model_id = Some(FREE.to_owned());
            configure(&mut settings);
            Tanuki::new(settings).unwrap().plugin(Door)
        };
        tanuki().migrate().await.unwrap();
        let running = tanuki().start().await.unwrap();
        Self { running, _database: database }
    }

    async fn send(&self, request: Request<Body>) -> Answer {
        let response = self.running.router.clone().oneshot(request).await.unwrap();
        let (status, headers) = (response.status(), response.headers().clone());
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap().to_vec();
        Answer { status, headers, body }
    }

    async fn get(&self, path: &str, headers: &[(&str, &str)]) -> Answer {
        let request =
            headers.iter().fold(Request::get(path), |request, (name, value)| request.header(*name, *value));
        self.send(request.body(Body::empty()).unwrap()).await
    }

    async fn write(&self, method: Method, path: &str, email: &str, body: Value) -> Answer {
        let request = Request::builder()
            .method(method)
            .uri(path)
            .header("x-email", email)
            .header("content-type", "application/json");
        self.send(request.body(Body::from(body.to_string())).unwrap()).await
    }

    async fn create_bot(&self, email: &str, name: &str) -> Answer {
        let draft = json!({ "name": name, "description": "Stands at the door", "soul": "Be brief." });
        self.write(Method::POST, "/bots", email, draft).await
    }

    async fn ask(&self, bot: &str) -> Value {
        let path = format!("/bots/{bot}/messages");
        let sent = self.write(Method::POST, &path, ADMIN, json!({ "text": "hello" })).await;
        assert!(sent.status.is_success(), "{}", String::from_utf8_lossy(&sent.body));
        let path = format!("{path}/{}", sent.json()["message_id"].as_str().unwrap());

        for _ in 0..200 {
            let message = self.get(&path, &[("x-email", ADMIN)]).await.json();

            if !message["status"].as_str().unwrap().eq_ignore_ascii_case("pending") {
                return message;
            }

            tokio::time::sleep(Duration::from_millis(100)).await;
        }

        panic!("{bot} never answered");
    }

    async fn close(self) {
        self.running.stop(Shutdown::Drained).await;
    }
}

fn few(count: u32) -> NonZeroU32 {
    NonZeroU32::new(count).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_person_who_asks_too_often_waits() {
    let site = Site::open(|settings| settings.requests_per_minute = few(2)).await;

    for _ in 0..2 {
        assert_eq!(site.get("/bots", &[("x-email", PERSON)]).await.status, StatusCode::OK);
    }

    let refused = site.get("/bots", &[("x-email", PERSON)]).await;
    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS);
    assert!((1..=60).contains(&refused.header("retry-after").parse().unwrap()));
    assert_eq!(site.get("/bots", &[("x-email", ADMIN)]).await.status, StatusCode::OK);
    assert_eq!(site.get("/livez", &[]).await.status, StatusCode::OK);
    site.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_address_is_limited_by_what_the_trusted_proxy_wrote() {
    let site = Site::open(|settings| {
        settings.client_address_header = Some("x-client".parse().unwrap());
        settings.address_requests_per_minute = few(4);
    })
    .await;
    let from = |address: &'static str| [("x-client", address), ("x-email", PERSON)];

    for _ in 0..4 {
        assert_eq!(site.get("/bots", &from("spoofed, 2001:db8::1")).await.status, StatusCode::OK);
    }

    let refused = site.get("/bots", &from("2001:db8::2")).await;
    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(site.get("/bots", &from("2001:db8:0:1::1")).await.status, StatusCode::OK);
    assert_eq!(site.get("/livez", &from("2001:db8::2")).await.status, StatusCode::OK);

    for _ in 0..6 {
        assert_eq!(site.get("/bots", &from("nonsense")).await.status, StatusCode::OK);
    }

    site.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn every_answer_carries_protective_headers() {
    let site = Site::open(|_| ()).await;

    for path in ["/livez", "/bots", "/nowhere", "/docs/", "/openapi.json"] {
        let answer = site.get(path, &[]).await;
        assert_eq!(answer.header("x-content-type-options"), "nosniff", "{path}");
        assert_eq!(answer.header("x-frame-options"), "DENY", "{path}");
        assert_eq!(answer.header("referrer-policy"), "no-referrer", "{path}");
        assert_eq!(answer.header("cache-control"), "private, no-store", "{path}");
        assert_eq!(answer.header("cross-origin-opener-policy"), "same-origin", "{path}");
        assert!(answer.header("content-security-policy").starts_with("default-src 'none'"), "{path}");
        assert!(answer.header("strict-transport-security").starts_with("max-age="), "{path}");
        assert!(answer.headers.contains_key("permissions-policy"), "{path}");
    }

    assert_eq!(site.get("/docs/", &[]).await.status, StatusCode::NOT_FOUND);
    assert_eq!(site.get("/openapi.json", &[]).await.status, StatusCode::NOT_FOUND);
    site.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_api_reference_opens_only_when_asked_for() {
    let site = Site::open(|settings| settings.api_docs = true).await;
    let page = site.get("/docs/", &[]).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.header("content-security-policy").contains("script-src 'self'"));
    assert!(!String::from_utf8(page.body).unwrap().contains("<script>"));
    assert!(site.get("/openapi.json", &[]).await.json()["paths"]["/bots"].is_object());
    site.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bot_someone_cannot_reach_looks_like_no_bot() {
    let site = Site::open(|_| ()).await;
    assert_eq!(site.create_bot(ADMIN, "scout").await.status, StatusCode::CREATED);
    let person = [("x-email", PERSON)];

    for suffix in ["", "/grants", "/connections"] {
        let hidden = site.get(&format!("/bots/scout{suffix}"), &person).await;
        let unknown = site.get(&format!("/bots/ghost{suffix}"), &person).await;
        assert_eq!((hidden.status, unknown.status), (StatusCode::NOT_FOUND, StatusCode::NOT_FOUND));
        let shown = String::from_utf8(hidden.body).unwrap().replace("scout", "ghost");
        assert_eq!(shown, String::from_utf8(unknown.body).unwrap());
    }

    let grant = json!({ "email": PERSON, "level": "use" });
    assert_eq!(site.write(Method::PUT, "/bots/scout/grants", ADMIN, grant).await.status, StatusCode::OK);
    assert_eq!(site.get("/bots/scout", &person).await.status, StatusCode::OK);

    for suffix in ["/grants", "/connections"] {
        let refused = site.get(&format!("/bots/scout{suffix}"), &person).await;
        assert_eq!(refused.status, StatusCode::FORBIDDEN);
        assert!(String::from_utf8(refused.body).unwrap().contains(ADMIN));
    }

    site.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_person_makes_a_limited_number_of_bots() {
    let site = Site::open(|settings| settings.bots_per_person = 1).await;
    assert_eq!(site.create_bot(PERSON, "first").await.status, StatusCode::CREATED);
    assert_eq!(site.create_bot(PERSON, "second").await.status, StatusCode::CONFLICT);

    for (email, level) in [(ADMIN, "owner"), (PERSON, "edit")] {
        let grant = json!({ "email": email, "level": level });
        let shared = site.write(Method::PUT, "/bots/first/grants", PERSON, grant).await;
        assert_eq!(shared.status, StatusCode::OK);
    }

    assert_eq!(site.create_bot(PERSON, "second").await.status, StatusCode::CONFLICT);
    assert_eq!(site.create_bot(ADMIN, "third").await.status, StatusCode::CREATED);
    assert_eq!(site.create_bot(ADMIN, "fourth").await.status, StatusCode::CREATED);

    let deleted = site.write(Method::DELETE, "/bots/first", ADMIN, Value::Null).await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    assert_eq!(site.create_bot(PERSON, "second").await.status, StatusCode::CREATED);
    site.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn only_an_admin_takes_a_name_an_mcp_client_uses() {
    let grant = json!({ "token": CLIENT_TOKEN, "user_id": Uuid::now_v7(), "bot": "clerk", "tools": [] });
    let site =
        Site::open(|settings| settings.mcp_grants = vec![serde_json::from_value(grant.clone()).unwrap()])
            .await;
    assert_eq!(site.create_bot(PERSON, "clerk").await.status, StatusCode::FORBIDDEN);
    assert_eq!(site.create_bot(PERSON, "porter").await.status, StatusCode::CREATED);

    let renamed = site.write(Method::PATCH, "/bots/porter", PERSON, json!({ "name": "clerk" })).await;
    assert_eq!(renamed.status, StatusCode::FORBIDDEN);
    let renamed = site.write(Method::PATCH, "/bots/porter", ADMIN, json!({ "name": "clerk" })).await;
    assert_eq!(renamed.status, StatusCode::OK);
    site.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bot_without_limits_of_its_own_gets_the_defaults() {
    let site = Site::open(|settings| {
        settings.default_hourly_requests = few(2);
        settings.default_daily_usd = 1.into();
    })
    .await;
    site.create_bot(ADMIN, "spender").await;
    assert_eq!(site.ask("spender").await["status"], "completed");
    let stopped = site.ask("spender").await.to_string();
    assert!(stopped.contains("spending limit"), "{stopped}");

    let raised = json!({ "daily_usd": "10" });
    let raised = site.write(Method::PUT, "/bots/spender/controls", ADMIN, raised).await;
    assert_eq!(raised.status, StatusCode::OK, "{}", String::from_utf8_lossy(&raised.body));
    assert_eq!(site.ask("spender").await["status"], "completed");
    let stopped = site.ask("spender").await.to_string();
    assert!(stopped.contains("model request limit"), "{stopped}");

    site.create_bot(ADMIN, "unpriced").await;
    let changes = json!({ "model_id": UNPRICED });
    assert_eq!(site.write(Method::PATCH, "/bots/unpriced", ADMIN, changes).await.status, StatusCode::OK);
    assert_eq!(site.ask("unpriced").await["status"], "completed");
    site.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn all_bots_together_stay_under_the_ceiling() {
    let site = Site::open(|settings| settings.daily_usd = Some(1.into())).await;
    site.create_bot(ADMIN, "first").await;
    site.create_bot(ADMIN, "second").await;
    assert_eq!(site.ask("first").await["status"], "completed");
    let stopped = site.ask("second").await.to_string();
    assert!(stopped.contains("All bots together"), "{stopped}");

    let deleted = site.write(Method::DELETE, "/bots/first", ADMIN, Value::Null).await;
    assert_eq!(deleted.status, StatusCode::NO_CONTENT);
    let stopped = site.ask("second").await.to_string();
    assert!(stopped.contains("All bots together"), "{stopped}");
    site.close().await;
}

#[event("door.note.left")]
struct NoteLeft {
    text: String,
}

#[tokio::test(flavor = "multi_thread")]
async fn a_null_character_never_reaches_the_database() {
    let site = Site::open(|_| ()).await;
    let left = NoteLeft { text: "before\0after".to_owned() };
    let id = tanuki_testing::emit(&site.running, left).await;
    let scope = scope(&site.running);
    let stored = site.running.log().get(scope.db(), id).await.unwrap().unwrap();
    assert_eq!(stored.on::<NoteLeft>().unwrap().text, "beforeafter");
    drop(scope);
    site.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_mcp_client_spends_its_owners_requests() {
    let grant = json!({ "token": CLIENT_TOKEN, "user_id": Uuid::now_v7(), "bot": "clerk", "tools": [] });
    let site = Site::open(|settings| {
        settings.requests_per_minute = few(1);
        settings.mcp_grants = vec![serde_json::from_value(grant.clone()).unwrap()];
    })
    .await;
    let ping = || {
        Request::post("/mcp")
            .header("authorization", format!("Bearer {CLIENT_TOKEN}"))
            .header("content-type", "application/json")
            .body(Body::from(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string()))
            .unwrap()
    };
    assert_ne!(site.send(ping()).await.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(site.send(ping()).await.status, StatusCode::TOO_MANY_REQUESTS);
    site.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_unfinished_body_keeps_no_database_connection() {
    let site = Site::open(|_| ()).await;
    let unfinished = || {
        let body = Body::from_stream(futures::stream::pending::<Result<Vec<u8>, std::io::Error>>());
        let request = Request::post("/bots").header("x-email", PERSON).body(body).unwrap();
        tokio::spawn(site.running.router.clone().oneshot(request))
    };
    let waiting: Vec<_> = (0..60).map(|_| unfinished()).collect();
    tokio::time::sleep(Duration::from_secs(1)).await;

    let asked = tokio::time::timeout(Duration::from_secs(5), site.get("/bots", &[("x-email", ADMIN)])).await;
    assert_eq!(asked.unwrap().status, StatusCode::OK);
    waiting.iter().for_each(tokio::task::JoinHandle::abort);
    site.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_account_follows_its_address_so_the_next_holder_starts_afresh() {
    let site = Site::open(|_| ()).await;
    let id = async |badge: &str, email: &str| {
        let answer = site.get("/users/me", &[("x-badge", badge), ("x-email", email)]).await;
        assert_eq!(answer.status, StatusCode::OK);
        let person = answer.json();
        (person["id"].clone(), person["email"].clone())
    };

    let (first, _) = id("one", "ada@example.org").await;
    assert_eq!(id("one", "ada.l@example.org").await, (first.clone(), json!("ada.l@example.org")));
    assert_ne!(id("two", "ada@example.org").await.0, first);
    assert_eq!(id("one", "ada@example.org").await, (first, json!("ada.l@example.org")));
    site.close().await;
}
