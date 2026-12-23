use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use reqwest::{Client, StatusCode};
use serde_json::{Value, json};
use sqlx::{query, query_scalar};
use tanuki::axum::http::request::Parts;
use tanuki::clock::utc_now;
use tanuki::hooks::Owner;
use tanuki::prelude::*;
use tanuki::schema::identity::VerifiedIdentity;
use tanuki::schema::subscription::{
    SubscriptionCondition, SubscriptionCreate, SubscriptionFilter, SubscriptionOrigin,
};
use tanuki::services::{Access, Author};
use tanuki_core::engine::{HookRegistry, Shutdown};
use tanuki_core::queries::{bot as bots, subscription as subscriptions};
use tanuki_core::{Running, Tanuki};
use tanuki_testing::{Database, emit, scope, settings, wait_for};
use tokio::net::TcpListener;

const ADMIN: &str = "admin@example.org";
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

#[event("delivery.message.written")]
struct Written {
    request_id: Uuid,
}

#[event("delivery.message.requested")]
struct DeliveryRequested {
    #[serde(default)]
    external: bool,
}

#[event("delivery.message.received", store_unmatched = false, is(Conversational))]
struct MessageReceived {
    thread: String,
    mentioned: bool,
}

impl Conversational for MessageReceived {
    fn conversation_key(&self) -> String {
        self.thread.clone()
    }

    fn actor_id(&self) -> String {
        "actor".to_owned()
    }

    fn memory_actor_id(&self) -> String {
        "public".to_owned()
    }
}

#[derive(Debug, thiserror::Error, Failure)]
enum DeliveryError {
    #[error("provider offline")]
    #[failure(permanent)]
    Offline,
    #[error("delivery interrupted")]
    Interrupted,
}

#[derive(Default)]
struct Provider {
    online: AtomicBool,
    operation_id: OnceLock<Uuid>,
}

#[plugin("delivery", roles(IdentitySource))]
#[derive(Clone, Default)]
struct Delivery {
    provider: Arc<Provider>,
}

impl Plugin for Delivery {}

#[async_trait]
impl IdentitySource for Delivery {
    async fn identify(&self, _: &Scope, request: &Parts) -> Result<Option<VerifiedIdentity>> {
        let Some(email) = request.headers.get("x-email").and_then(|email| email.to_str().ok()) else {
            return Ok(None);
        };

        let identity = json!({ "plugin": "delivery", "external_id": email, "email": email });
        Ok(Some(serde_json::from_value(identity)?))
    }
}

#[hooks]
impl Delivery {
    #[hook(when = |event| !event.external, partition = |_event| "ordered".to_owned())]
    async fn send(&self, request: On<DeliveryRequested>, events: EventSink) -> Result {
        events.emit(Written { request_id: request.id() }.keyed(request.id().to_string())).await?;

        if !self.provider.online.load(Ordering::SeqCst) {
            return Err(DeliveryError::Offline.into());
        }

        Ok(())
    }

    #[hook(external_write, when = |event| event.external)]
    async fn publish(&self, _request: On<DeliveryRequested>, context: HookContext) -> Result {
        self.provider.operation_id.get_or_init(|| context.operation_id.unwrap());
        Err(DeliveryError::Interrupted.into())
    }
}

struct Dashboard {
    client: Client,
    address: String,
}

impl Dashboard {
    async fn open(running: &Running) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let router = running.router.clone();
        tokio::spawn(async move { tanuki::axum::serve(listener, router).await.unwrap() });
        Self { client: Client::new(), address }
    }

    async fn failures(&self) -> Vec<Value> {
        let request = self.client.get(format!("{}/hook-failures?limit=2", self.address));
        let answer = request.header("x-email", ADMIN).send().await.unwrap();
        assert_eq!(answer.status(), StatusCode::OK);
        answer.json().await.unwrap()
    }

    async fn post(&self, failure: &Value, action: &str) -> (StatusCode, Value) {
        let path = format!("{}/hook-failures/{}/{action}", self.address, failure["id"].as_str().unwrap());
        let answer = self.client.post(path).header("x-email", ADMIN).send().await.unwrap();
        (answer.status(), answer.json().await.unwrap())
    }
}

async fn start(database: &Database, delivery: &Delivery) -> Running {
    let tanuki = || {
        let mut settings = settings(&database.url);
        settings.admin_emails = vec![ADMIN.to_owned()];
        Tanuki::new(settings).unwrap().plugin(delivery.clone())
    };
    tanuki().migrate().await.unwrap();
    tanuki().start().await.unwrap()
}

async fn settle(running: &Running, workflow_id: &str) {
    let settled = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let find = "SELECT status FROM dbos.workflow_status WHERE workflow_uuid = $1";
            let scope = scope(running);
            let status: Option<String> =
                query_scalar(find).bind(workflow_id).fetch_optional(scope.db()).await.unwrap();

            if matches!(status.as_deref(), Some("SUCCESS" | "ERROR")) {
                return;
            }

            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    });
    settled.await.unwrap_or_else(|_| panic!("{workflow_id} never finished"));
}

async fn archivable(running: &Running) -> Vec<Uuid> {
    let scope = scope(running);
    let before = utc_now() - 59 * DAY;
    let found = running.log().take_archivable(scope.db(), before, 100).await.unwrap();
    found.into_iter().map(|event| event.id).collect()
}

#[test]
fn duplicate_declarations_are_refused() {
    let delivery = || Arc::new(Delivery::default());
    let repeated = PluginRegistry::new(vec![delivery(), delivery()]).err().unwrap();
    assert_eq!(repeated.name(), "PluginRegistrationError");

    let plugins = Arc::new(PluginRegistry::new(vec![delivery()]).unwrap());
    let owners: Vec<Arc<dyn Owner>> = vec![delivery()];
    let repeated = HookRegistry::new(owners, Vec::new(), plugins).err().unwrap();
    assert_eq!(repeated.name(), "HookRegistrationError");
}

#[test]
fn events_stored_by_older_versions_still_parse() {
    let fired = ScheduleFired { name: "daily".to_owned(), at: utc_now() }.into_occurrence();
    let mut stored = fired.payload().unwrap();
    stored.remove("at");
    stored.insert("slot".to_owned(), json!("old"));
    let read = Occurrence::parse(ScheduleFired::kind(), stored).unwrap();
    assert_eq!(read.on::<ScheduleFired>().unwrap().at, fired.envelope.occurred_at);

    let requested = json!({
        "bot_id": Uuid::now_v7(),
        "origin_event_id": Uuid::now_v7(),
        "origin_plugin": null,
        "conversation_key": "thread",
        "delivery": "origin",
        "subscription_id": null,
        "actor_id": "actor",
        "memory_actor_id": "private",
        "instruction": null,
    });
    let Value::Object(mut stored) = requested else { unreachable!() };
    let current = Occurrence::parse(BotTurnRequested::kind(), stored.clone()).unwrap();
    stored.insert("max_concurrency".to_owned(), json!(2));
    stored.insert("id".to_owned(), json!(current.id()));
    stored.insert("occurred_at".to_owned(), json!(current.envelope.occurred_at));
    let read = Occurrence::parse(BotTurnRequested::kind(), stored).unwrap();
    assert_eq!(read.payload().unwrap(), current.payload().unwrap());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rolled_back_event_leaves_nothing_behind() {
    let database = Database::create().await;
    let running = start(&database, &Delivery::default()).await;
    let request = DeliveryRequested { external: false }.into_occurrence();

    let scope = scope(&running);
    running.log().append(scope.db(), request.clone(), Some(DAY)).await.unwrap();
    scope.db().rollback().await.unwrap();

    assert!(running.log().get(scope.db(), request.id()).await.unwrap().is_none());
    let find = "SELECT count(*) FROM dbos.workflow_status WHERE workflow_uuid = $1";
    let workflows: i64 = query_scalar(find)
        .bind(format!("{}:delivery.send", request.id()))
        .fetch_one(scope.db())
        .await
        .unwrap();
    assert_eq!(workflows, 0);
    drop(scope);
    running.stop(Shutdown::Drained).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_hook_waits_for_an_admin() {
    let (database, delivery) = (Database::create().await, Delivery::default());
    let running = start(&database, &delivery).await;
    let dashboard = Dashboard::open(&running).await;
    let anonymous = dashboard.client.get(format!("{}/hook-failures", dashboard.address)).send().await;
    assert_eq!(anonymous.unwrap().status(), StatusCode::UNAUTHORIZED);

    let old = utc_now() - 60 * DAY;
    let root = Written { request_id: Uuid::now_v7() }.draft().occurred_at(old);
    let request = DeliveryRequested { external: false }.caused_by(&root.envelope).occurred_at(old);
    let request = request.into_occurrence();
    let root_id = emit(&running, root).await;
    emit(&running, request.clone()).await;
    emit(&running, request.clone()).await;
    let external_id = emit(&running, DeliveryRequested { external: true }).await;

    settle(&running, &format!("{}:delivery.send", request.id())).await;
    settle(&running, &format!("{external_id}:delivery.publish")).await;
    let key = request.id().to_string();
    assert!(running.log().find(scope(&running).db(), &key).await.unwrap().is_none());
    assert!(archivable(&running).await.iter().all(|id| ![root_id, request.id()].contains(id)));

    let failures = dashboard.failures().await;
    let about = |id: Uuid| failures.iter().find(|failure| failure["event_id"] == json!(id)).unwrap();
    let uncertain = about(external_id);
    assert_eq!(uncertain["operation_id"], json!(delivery.provider.operation_id.get().unwrap()));
    assert_eq!(dashboard.post(uncertain, "retry").await.0, StatusCode::CONFLICT);
    assert_eq!(dashboard.post(uncertain, "resolve").await.0, StatusCode::OK);
    assert_eq!(dashboard.post(uncertain, "resolve").await.0, StatusCode::NOT_FOUND);

    delivery.provider.online.store(true, Ordering::SeqCst);
    let blocked = about(request.id());
    let (first, second) = tokio::join!(dashboard.post(blocked, "retry"), dashboard.post(blocked, "retry"));
    let mut statuses = [first.0, second.0];
    statuses.sort_unstable();
    assert_eq!(statuses, [StatusCode::ACCEPTED, StatusCode::NOT_FOUND]);
    let written = wait_for(&running, &key).await;
    assert_eq!(written.on::<Written>().unwrap().request_id, request.id());

    let accepted = if first.0 == StatusCode::ACCEPTED { first.1 } else { second.1 };
    settle(&running, &format!("{}:delivery.send", accepted["id"].as_str().unwrap())).await;
    let released = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let released = archivable(&running).await;

            if [root_id, request.id()].iter().all(|id| released.contains(id)) {
                return;
            }

            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    });
    released.await.expect("a hook still holds the settled events");

    let forgetting = scope(&running);
    running.log().forget(forgetting.db(), &[root_id, request.id()]).await.unwrap();
    forgetting.db().commit().await.unwrap();
    emit(&running, request.clone()).await;
    assert!(running.log().get(scope(&running).db(), request.id()).await.unwrap().is_none());
    running.stop(Shutdown::Drained).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_rapid_follow_up_joins_the_conversation() {
    let database = Database::create().await;
    let running = start(&database, &Delivery::default()).await;
    let started = wait_for(&running, &format!("tanuki.started:{}", running.context.version)).await;
    settle(&running, &format!("{}:bots.sync_builtins", started.id())).await;

    let scope = scope(&running);
    let bot = bots::find_bot(scope.db(), "geppetto").await.unwrap().unwrap();
    let author = Author { name: "test".to_owned(), user_id: None, origin: SubscriptionOrigin::System };
    let mentioned = vec![SubscriptionCondition::equals("mentioned", true)];

    for filter in [
        SubscriptionFilter { conditions: mentioned, in_conversation: false },
        SubscriptionFilter { conditions: Vec::new(), in_conversation: true },
    ] {
        let draft = SubscriptionCreate {
            event_type: "delivery.message.received".parse().unwrap(),
            filter,
            instruction: None,
            delivery: TurnDelivery::Origin,
            expires_at: None,
        };
        subscriptions::create_subscription(scope.db(), bot.id, &draft, &author).await.unwrap();
    }

    let message = |thread: &str, mentioned| MessageReceived { thread: thread.to_owned(), mentioned };
    scope.events().emit(message("thread", true)).await.unwrap();
    let reply = scope.events().emit(message("thread", false)).await.unwrap();
    let unrelated = scope.events().emit(message("elsewhere", false)).await.unwrap();

    assert!(running.log().get(scope.db(), reply.id).await.unwrap().is_some());
    assert!(running.log().get(scope.db(), unrelated.id).await.unwrap().is_none());
    drop(scope);
    running.stop(Shutdown::Drained).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn old_records_are_pruned() {
    let database = Database::create().await;
    let running = start(&database, &Delivery::default()).await;
    let fresh = emit(&running, DeliveryRequested { external: false }).await;
    let stale = emit(&running, DeliveryRequested { external: false }).await;
    let workflow = |id: Uuid| format!("{id}:delivery.send");
    settle(&running, &workflow(fresh)).await;
    settle(&running, &workflow(stale)).await;

    let ageing = scope(&running);
    let old = utc_now() - 91 * DAY;
    query("UPDATE dbos.workflow_status SET completed_at = $1 WHERE workflow_uuid = $2")
        .bind(old.timestamp_millis())
        .bind(workflow(stale))
        .execute(ageing.db())
        .await
        .unwrap();
    query(
        "UPDATE events SET occurred_at = $1
        WHERE id = (SELECT failure_id FROM event_reactions WHERE event_id = $2)",
    )
    .bind(old)
    .bind(stale)
    .execute(ageing.db())
    .await
    .unwrap();
    query("INSERT INTO event_keys (key, created_at) VALUES ('spent', $1), ('recent', now())")
        .bind(old)
        .execute(ageing.db())
        .await
        .unwrap();
    query("UPDATE event_keys SET created_at = $1 WHERE key <> 'recent'")
        .bind(old)
        .execute(ageing.db())
        .await
        .unwrap();
    ageing.db().commit().await.unwrap();

    let fired = emit(&running, ScheduleFired { name: "tanuki.retention".to_owned(), at: utc_now() }).await;
    settle(&running, &format!("{fired}:retention.prune_workflows")).await;
    settle(&running, &format!("{fired}:retention.prune_records")).await;

    let checking = scope(&running);
    let workflows: Vec<String> =
        query_scalar("SELECT workflow_uuid FROM dbos.workflow_status WHERE workflow_uuid = ANY($1)")
            .bind([workflow(fresh), workflow(stale)])
            .fetch_all(checking.db())
            .await
            .unwrap();
    assert_eq!(workflows, [workflow(fresh)]);
    let failed: Vec<Uuid> = query_scalar("SELECT event_id FROM event_reactions WHERE failure_id IS NOT NULL")
        .fetch_all(checking.db())
        .await
        .unwrap();
    assert_eq!(failed, [fresh]);
    let keys: Vec<String> = query_scalar(
        "SELECT key FROM event_keys WHERE NOT EXISTS (SELECT 1 FROM events WHERE events.key = event_keys.key)",
    )
    .fetch_all(checking.db())
    .await
    .unwrap();
    assert_eq!(keys, ["recent"]);
    assert!(running.log().get(checking.db(), stale).await.unwrap().is_some());
    drop(checking);
    running.stop(Shutdown::Drained).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn two_owners_cannot_remove_each_other() {
    let database = Database::create().await;
    let running = start(&database, &Delivery::default()).await;
    let started = wait_for(&running, &format!("tanuki.started:{}", running.context.version)).await;
    settle(&running, &format!("{}:bots.sync_builtins", started.id())).await;

    let granting = scope(&running);
    let bot = bots::find_bot(granting.db(), "geppetto").await.unwrap().unwrap();
    let access = granting.get::<dyn Access>().await.unwrap();

    for email in ["one@example.org", "two@example.org"] {
        access.grant(&bot, email, BotAccessLevel::Owner, None).await.unwrap();
    }

    granting.db().commit().await.unwrap();
    let revoke = async |email: &str| {
        let revoking = scope(&running);
        let access = revoking.get::<dyn Access>().await.unwrap();
        let revoked = access.revoke(&bot, email, None).await;
        tokio::time::sleep(Duration::from_millis(300)).await;

        match revoked {
            Ok(()) => revoking.db().commit().await.is_ok(),
            Err(_) => false,
        }
    };
    let (first, second) = tokio::join!(revoke("one@example.org"), revoke("two@example.org"));
    assert_ne!(first, second);
    running.stop(Shutdown::Drained).await;
}
