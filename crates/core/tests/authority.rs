use std::sync::Mutex;
use std::time::Duration;

use serde_json::{Value, json};
use sqlx::query;
use tanuki::axum::body::{Body, to_bytes};
use tanuki::axum::extract::Request;
use tanuki::axum::http::request::{Builder, Parts};
use tanuki::axum::http::{Method, StatusCode};
use tanuki::hooks::Owner;
use tanuki::memory::private_memory_actor;
use tanuki::prelude::*;
use tanuki::protocol::{CALL_ID_META, HarnessResult, TurnUsage};
use tanuki::schema::access::TurnInitiator;
use tanuki::schema::bot::{BotConfig, BotCreate};
use tanuki::schema::identity::VerifiedIdentity;
use tanuki::schema::mcp::McpRequest;
use tanuki::schema::subscription::{SubscriptionCreate, SubscriptionFilter, SubscriptionOrigin};
use tanuki::schema::turn::TurnInput;
use tanuki::services::{Access, Author, Bots, Identities, Subscriptions};
use tanuki::tool::Toolset;
use tanuki::turn::{HarnessTurn, SubscriptionRule, ToolRequirements};
use tanuki_core::engine::Shutdown;
use tanuki_core::tools::ConnectionTool;
use tanuki_core::{Running, Tanuki};
use tanuki_testing::rehearsal::say;
use tanuki_testing::{Database, bot, emit, scope, settings, tool_context, wait_for};
use tower::ServiceExt;

const EMAIL_HEADER: &str = "x-email";
const ADMIN: &str = "admin@example.org";
const GUEST: &str = "guest@example.org";
const STRANGER: &str = "stranger@example.org";
const TOKEN: &str = "a-token-made-for-this-test-and-nothing-else";
const PATIENCE: Duration = Duration::from_secs(30);

#[event("desk.message.posted", is(Conversational), trigger_fields(team, channel))]
struct MessagePosted {
    team: String,
    channel: String,
    email: String,
    text: String,
}

impl Conversational for MessagePosted {
    fn conversation_key(&self) -> String {
        format!("desk:{}", self.channel)
    }

    fn actor_id(&self) -> String {
        format!("desk-{}", self.email)
    }

    fn memory_actor_id(&self) -> String {
        private_memory_actor(&["desk", &self.channel])
    }
}

#[schema]
struct Vault {
    drawer: String,
}

#[schema]
struct Post {
    team: String,
    channel: String,
}

struct DeskTool;

#[tools("desk", external_write = false)]
impl DeskTool {
    #[tool("Open a drawer", confirm)]
    async fn open_vault(&self, vault: Vault) -> Result<String> {
        Ok(format!("Opened {}", vault.drawer))
    }

    #[tool("Post in a channel")]
    async fn post(&self, post: Post) -> Result<String> {
        Ok(format!("Posted in {}", post.channel))
    }
}

#[derive(Default)]
struct Channel {
    posts: Mutex<Vec<String>>,
}

#[async_trait]
impl Replies<MessagePosted> for Channel {
    async fn post_message(&self, message: &On<BotMessageRequested>, _: &On<MessagePosted>) -> Result {
        self.posts.lock().unwrap().push(message.text.clone());
        Ok(())
    }

    async fn post_notice(&self, notice: &On<BotNoticeRequested>, _: &On<MessagePosted>) -> Result {
        self.posts.lock().unwrap().push(notice.text.clone());
        Ok(())
    }

    async fn mark_hop_limit(&self, _: &On<BotTurnSkipped>, _: &On<MessagePosted>) -> Result {
        Ok(())
    }

    async fn refuse_access(&self, _: &On<BotTurnSkipped>, _: &On<MessagePosted>) -> Result<bool> {
        Ok(false)
    }
}

#[plugin("desk", roles(IdentitySource, Observer, ReplyChannel, Runtime, TurnSource))]
#[derive(Clone, Default)]
struct Desk {
    channel: Arc<Channel>,
}

#[async_trait]
impl Plugin for Desk {
    fn permissions(&self) -> Vec<ToolPermission> {
        DeskTool::permissions()
    }

    async fn turn(&self, _: &Scope, _: &ToolContext) -> Result<PluginTurn> {
        let subscription = SubscriptionRule {
            event_type: MessagePosted::NAME.to_owned(),
            group: "team".to_owned(),
            target: "channel".to_owned(),
        };
        let requirements =
            ToolRequirements { subscription: Some(subscription), ..ToolRequirements::default() };
        let turn =
            PluginTurn { requirements: [("post".to_owned(), requirements)].into(), ..PluginTurn::default() };
        Ok(turn.tool(Arc::new(DeskTool)))
    }
}

#[async_trait]
impl IdentitySource for Desk {
    async fn identify(&self, _scope: &Scope, request: &Parts) -> Result<Option<VerifiedIdentity>> {
        let email = request.headers.get(EMAIL_HEADER).map(|email| email.to_str().unwrap());

        Ok(email.map(|email| VerifiedIdentity {
            plugin: self.name().parse().unwrap(),
            external_id: email.parse().unwrap(),
            email: email.parse().unwrap(),
        }))
    }
}

#[async_trait]
impl TurnSource for Desk {
    async fn compose_turn(&self, _: &Scope, event: &Occurrence, _: &Bot) -> Result<Option<TurnInput>> {
        Ok(event.on::<MessagePosted>().map(|message| TurnInput::new("Desk", &message.text)))
    }

    async fn initiator(&self, _: &Scope, event: &Occurrence) -> Result<Option<TurnInitiator>> {
        let identity = event.on::<MessagePosted>().map(|message| VerifiedIdentity {
            plugin: self.name().parse().unwrap(),
            external_id: message.email.parse().unwrap(),
            email: message.email.parse().unwrap(),
        });
        Ok(identity.map(|identity| TurnInitiator { user_id: None, identity: Some(identity) }))
    }
}

#[async_trait]
impl Observer for Desk {
    async fn refuses(&self, _: &Scope, _: &Bot, _: &SubscriptionCreate) -> Result<Option<String>> {
        Ok(None)
    }
}

#[async_trait]
impl ReplyChannel for Desk {
    type Origin = MessagePosted;

    async fn replies(&self, _: &Scope) -> Result<Dep<dyn Replies<MessagePosted>>> {
        Ok(Dep::new(self.channel.clone()))
    }
}

#[async_trait]
impl Runtime for Desk {
    fn models(&self) -> Vec<ModelChoice> {
        vec![ModelChoice {
            model_id: "model".to_owned(),
            name: "Model".to_owned(),
            summary: String::new(),
            best_for: String::new(),
            alternatives: Vec::new(),
            deprecated: false,
        }]
    }

    async fn dispatch(&self, turn: &HarnessTurn) -> Result<HarnessResult> {
        turn.journal.resume(0);

        let start = turn.text.find('{').expect("the message holds a call");
        let mut calls = serde_json::Deserializer::from_str(&turn.text[start..]).into_iter::<Value>();
        let request: McpRequest = serde_json::from_value(calls.next().unwrap()?)?;
        let response = turn.tools.answer(request).await?.expect("a call has an answer");
        let output = serde_json::to_string(&response)?;

        if turn.sends_messages {
            say(turn, &output).await?;
        }

        Ok(HarnessResult { output, usage: TurnUsage::ZERO, messages: Vec::new(), state: Value::Null })
    }
}

fn call(tool: &str, arguments: Value, call_id: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": { "name": tool, "arguments": arguments, "_meta": { CALL_ID_META: call_id } },
    })
}

struct Office {
    _database: Database,
    running: Running,
    channel: Arc<Channel>,
    bot: Bot,
}

impl Office {
    async fn open() -> Self {
        let database = Database::create().await;
        let caller = Uuid::now_v7();
        let grant = json!([{ "token": TOKEN, "user_id": caller, "bot": "clerk", "tools": ["open_vault"] }]);
        let desk = Desk::default();
        let tanuki = || {
            let mut settings = settings(&database.url);
            settings.admin_emails = vec![ADMIN.to_owned()];
            settings.default_model_id = Some("desk:model".to_owned());
            settings.mcp_grants = serde_json::from_value(grant.clone()).unwrap();
            Tanuki::new(settings).unwrap().plugin(desk.clone())
        };

        tanuki().migrate().await.unwrap();
        let running = tanuki().start().await.unwrap();
        let scope = scope(&running);
        query("INSERT INTO users (id, email) VALUES ($1, 'caller@example.org')")
            .bind(caller)
            .execute(scope.db())
            .await
            .unwrap();

        let identities = scope.get::<dyn Identities>().await.unwrap();
        let access = scope.get::<dyn Access>().await.unwrap();
        let owner = identities.ensure_user(ADMIN).await.unwrap();
        let draft = BotCreate {
            name: "clerk".parse().unwrap(),
            display_name: None,
            description: "Keeps the vault".parse().unwrap(),
            soul: "Be brief.".parse().unwrap(),
            model_id: None,
            tools: Vec::new(),
            config: BotConfig::default(),
            avatar: None,
            can_join_teams: true,
        };
        let bot = scope.get::<dyn Bots>().await.unwrap().create(draft, owner.id).await.unwrap();

        for email in [GUEST, STRANGER, "caller@example.org"] {
            access.grant(&bot, email, BotAccessLevel::Use, Some(owner.id)).await.unwrap();
        }

        scope.db().commit().await.unwrap();
        let office = Self { _database: database, running, bot, channel: desk.channel };
        office.permit(ADMIN, "open_vault", "allow").await;
        office.permit(ADMIN, "post", "allow").await;
        office
    }

    async fn send(&self, email: &str, method: Method, path: &str, body: Value) -> (StatusCode, Value) {
        let request = Request::builder().method(method).uri(path).header(EMAIL_HEADER, email);
        self.answer(request.header("content-type", "application/json"), body).await
    }

    async fn answer(&self, request: Builder, body: Value) -> (StatusCode, Value) {
        let request = request.body(Body::from(body.to_string())).unwrap();
        let response = self.running.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap_or_default())
    }

    async fn permit(&self, email: &str, tool: &str, decision: &str) {
        self.permit_for("clerk", email, tool, decision).await;
    }

    async fn permit_for(&self, bot: &str, email: &str, tool: &str, decision: &str) {
        let path = format!("/bots/{bot}/permissions/{tool}");
        let (status, body) = self.send(email, Method::PUT, &path, json!({ "decision": decision })).await;
        assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    }

    async fn ask(&self, bot: &str, email: &str, call: &Value) -> String {
        let path = format!("/bots/{bot}/messages");
        let (status, sent) = self.send(email, Method::POST, &path, json!({ "text": call.to_string() })).await;
        assert!(status.is_success(), "{sent}");
        format!("{path}/{}", sent["message_id"].as_str().unwrap())
    }

    async fn read(&self, email: &str, message: &str) -> Value {
        let found = tokio::time::timeout(PATIENCE, async {
            loop {
                let (_, found) = self.send(email, Method::GET, message, Value::Null).await;

                if found["status"] != "pending" {
                    return found;
                }

                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        });
        found.await.expect("the message was never answered")
    }

    async fn outcome(&self, bot: &str, email: &str, call: &Value) -> String {
        let message = self.ask(bot, email, call).await;
        self.read(email, &message).await["text"].as_str().unwrap_or_default().to_owned()
    }

    async fn approvals(&self, email: &str) -> Vec<Value> {
        let (status, found) = self.send(email, Method::GET, "/bots/clerk/approvals", Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{found}");
        found.as_array().unwrap().clone()
    }

    async fn pending(&self) -> Value {
        let found = tokio::time::timeout(PATIENCE, async {
            loop {
                if let Some(approval) = self.approvals(ADMIN).await.pop() {
                    return approval;
                }

                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        });
        found.await.expect("nobody was asked")
    }

    async fn next_post(&self) -> String {
        let found = tokio::time::timeout(PATIENCE, async {
            loop {
                if let Some(text) = self.channel.posts.lock().unwrap().pop() {
                    return text;
                }

                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        });
        found.await.expect("nothing was posted")
    }

    async fn approve(&self, email: &str, approval: &Value) -> StatusCode {
        let path = format!("/bots/clerk/approvals/{}", approval["id"].as_str().unwrap());
        self.send(email, Method::PUT, &path, json!({ "approved": true })).await.0
    }

    async fn subscribe(&self, conditions: Value) {
        let filter = json!({ "conditions": conditions });
        let draft = SubscriptionCreate {
            event_type: MessagePosted::NAME.parse().unwrap(),
            filter: serde_json::from_value::<SubscriptionFilter>(filter).unwrap(),
            instruction: None,
            delivery: TurnDelivery::Origin,
            expires_at: None,
        };

        let scope = scope(&self.running);
        let subscriptions = scope.get::<dyn Subscriptions>().await.unwrap();
        subscriptions.subscribe(&self.bot, draft, &Author::system("desk")).await.unwrap();
        scope.db().commit().await.unwrap();
    }

    async fn close(self) {
        self.running.stop(Shutdown::Drained).await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn only_those_who_took_part_or_an_owner_confirm_a_call_and_only_an_owner_approves_one() {
    let office = Office::open().await;
    let open = call("open_vault", json!({ "drawer": "third" }), "call-1");

    office.subscribe(json!([])).await;
    let message = MessagePosted {
        team: "T1".to_owned(),
        channel: "C1".to_owned(),
        email: GUEST.to_owned(),
        text: open.to_string(),
    };
    emit(&office.running, message).await;
    let asked = office.pending().await;
    assert_eq!(asked["arguments"], r#"{"drawer":"third"}"#);
    assert_eq!(office.approvals(STRANGER).await, Vec::<Value>::new());
    assert_eq!(office.approve(STRANGER, &asked).await, StatusCode::CONFLICT);

    let told = office.next_post().await;
    assert!(told.contains(GUEST) && told.contains(ADMIN), "{told}");

    assert_eq!(office.approvals(GUEST).await, std::slice::from_ref(&asked));
    assert_eq!(office.approve(GUEST, &asked).await, StatusCode::OK);
    assert!(office.next_post().await.contains("Opened third"));
    assert_eq!(office.approve(GUEST, &asked).await, StatusCode::CONFLICT);

    office.permit(ADMIN, "open_vault", "approval").await;
    let message = office.ask("clerk", GUEST, &open).await;
    let asked = office.pending().await;
    assert_eq!(office.approvals(GUEST).await, Vec::<Value>::new());
    assert_eq!(office.approve(GUEST, &asked).await, StatusCode::CONFLICT);
    assert_eq!(office.approve(ADMIN, &asked).await, StatusCode::OK);
    assert!(office.read(GUEST, &message).await["text"].as_str().unwrap().contains("Opened third"));
    office.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_caller_without_a_conversation_cannot_confirm() {
    let office = Office::open().await;
    let request = Request::builder()
        .method(Method::POST)
        .uri("/mcp")
        .header("content-type", "application/json")
        .header("authorization", format!("Bearer {TOKEN}"));
    let (status, answered) =
        office.answer(request, call("open_vault", json!({ "drawer": "third" }), "call-1")).await;

    assert_eq!((status, &answered["result"]["isError"]), (StatusCode::OK, &json!(true)), "{answered}");
    let reason = answered["result"]["content"][0]["text"].as_str().unwrap();
    assert!(reason.contains("has to confirm this tool"), "{reason}");
    office.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_owner_sees_and_denies_the_tools_tanuki_brings() {
    let office = Office::open().await;
    let started = format!("{}:{}", TanukiStarted::NAME, office.running.context.version);
    wait_for(&office.running, &started).await;
    let path = "/bots/geppetto/permissions";
    let listed = tokio::time::timeout(PATIENCE, async {
        loop {
            let (status, listed) = office.send(ADMIN, Method::GET, path, Value::Null).await;

            if status == StatusCode::OK {
                return listed;
            }

            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    });
    let listed = listed.await.expect("the built-in bot never appeared");
    let find = |name: &str| listed.as_array().unwrap().iter().find(|tool| tool["name"] == name).unwrap();
    let granting = find("grant_access");
    assert_eq!(
        (&granting["plugin"], &granting["decision"], &granting["confirm"]),
        (&json!("tanuki"), &json!("allow"), &json!(true)),
    );
    assert_eq!(find("list_connections")["confirm"], false);

    for tool in ["create_bot", "update_bot", "update_config"] {
        assert_eq!(find(tool)["confirm"], true, "{tool}");
    }

    let widened = call("update_profile", json!({ "config": { "builtin_tools": ["shell"] } }), "call-1");
    assert!(office.outcome("clerk", ADMIN, &widened).await.contains(r#""isError":true"#));

    let list = call("list_connections", json!({}), "call-1");
    assert!(office.outcome("geppetto", ADMIN, &list).await.contains(r#""isError":false"#));
    assert!(office.outcome("geppetto", GUEST, &list).await.contains(r#""isError":true"#));

    office.permit_for("geppetto", ADMIN, "list_connections", "deny").await;
    let refused = office.outcome("geppetto", ADMIN, &list).await;
    assert!(!refused.contains(r#""isError":false"#), "{refused}");
    office.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_turn_nobody_started_has_no_admin_behind_it() {
    let office = Office::open().await;
    let scope = scope(&office.running);
    let tools = scope.get::<ConnectionTool>().await.unwrap();
    let context = tool_context(&scope, &bot("geppetto"), "private");

    for tool in ["list_connections", "list_connection_types"] {
        assert!(tools.call(&context, tool, json!({})).await.is_err(), "{tool}");
    }

    office.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_subscription_covers_only_the_channel_it_names() {
    let office = Office::open().await;
    let post = call("post", json!({ "team": "T1", "channel": "C1" }), "call-1");
    let team = json!({ "field": "team", "operator": "equals", "value": "T1" });
    let channel = |id: &str| json!({ "field": "channel", "operator": "equals", "value": id });

    for conditions in [json!([]), json!([team]), json!([team, channel("C2")])] {
        office.subscribe(conditions.clone()).await;
        let refused = office.outcome("clerk", GUEST, &post).await;
        assert!(refused.contains("denied by tool policy"), "{conditions}: {refused}");
    }

    office.subscribe(json!([team, channel("C1")])).await;
    let posted = office.outcome("clerk", GUEST, &post).await;
    assert!(posted.contains("Posted in C1"), "{posted}");
    office.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_id_is_short_and_plain() {
    let office = Office::open().await;
    let post = |call_id: &str| call("post", json!({ "team": "T1", "channel": "C1" }), call_id);

    for call_id in ["one\ntwo", &"a".repeat(201)] {
        let refused = office.outcome("clerk", GUEST, &post(call_id)).await;
        assert!(refused.contains("Invalid call ID"), "{refused}");
    }

    office.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_bot_has_room_for_only_so_many_subscriptions() {
    let office = Office::open().await;
    let scope = scope(&office.running);
    let subscriptions = scope.get::<dyn Subscriptions>().await.unwrap();
    let author = Author { origin: SubscriptionOrigin::User, ..Author::system("guest") };
    let draft = || SubscriptionCreate {
        event_type: MessagePosted::NAME.parse().unwrap(),
        filter: SubscriptionFilter::default(),
        instruction: None,
        delivery: TurnDelivery::Origin,
        expires_at: None,
    };

    for _ in 0..200 {
        subscriptions.subscribe(&office.bot, draft(), &author).await.unwrap();
    }

    let refused = subscriptions.subscribe(&office.bot, draft(), &author).await.unwrap_err();
    assert_eq!(refused.name(), "SubscriptionLimitError");
    scope.db().rollback().await.unwrap();
    office.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_person_with_too_many_waiting_requests_is_told_to_wait() {
    let office = Office::open().await;
    office.subscribe(json!([])).await;
    let message = |email: &str| MessagePosted {
        team: "T1".to_owned(),
        channel: "C1".to_owned(),
        email: email.to_owned(),
        text: call("post", json!({ "team": "T1", "channel": "C1" }), "call-1").to_string(),
    };

    let scope = scope(&office.running);
    let crowd = "WITH waiting AS (
            INSERT INTO events (id, type, key, payload, occurred_at, correlation_id, hops, created_at)
            SELECT lpad(to_hex(number), 32, '0')::uuid, 'bot.turn.requested', 'waiting:' || number,
                jsonb_build_object('actor_id', $1::text), now(), lpad(to_hex(number), 32, '0')::uuid, 0, now()
            FROM generate_series(1, 100) AS number
            RETURNING id
        )
        INSERT INTO event_reactions (event_id, hook, correlation_id, queue)
        SELECT id, 'turns.run_turn', id, 'turns' FROM waiting";
    query(crowd).bind(message(GUEST).actor_id()).execute(scope.db()).await.unwrap();
    scope.db().commit().await.unwrap();

    emit(&office.running, message(GUEST)).await;
    assert!(office.next_post().await.contains("100 requests waiting"));

    emit(&office.running, message(ADMIN)).await;
    assert!(office.next_post().await.contains("Posted in C1"));

    query("DELETE FROM event_reactions WHERE event_id < $1")
        .bind(Uuid::from_u128(1000))
        .execute(scope.db())
        .await
        .unwrap();
    scope.db().commit().await.unwrap();
    office.close().await;
}
