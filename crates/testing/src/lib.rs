pub mod program;
pub mod rehearsal;
pub mod rooms;

use std::cell::RefCell;
use std::path::Path;
use std::time::Duration;

use serde_json::json;
use sqlx::migrate::Migrator;
use sqlx::{AssertSqlSafe, Connection, PgConnection, PgPool};
use tanuki::clock::utc_now;
use tanuki::prelude::*;
use tanuki::services::{Bots, Identities};
use tanuki::settings::Settings;
use tanuki::tool::Participants;

use crate::rooms::RoomMessageReceived;

pub use tanuki_core::engine::Shutdown;
pub use tanuki_core::{Running, Tanuki};

thread_local! {
    static DROPPED_AFTER_THE_RUNTIME: RefCell<Vec<Leftover>> = const { RefCell::new(Vec::new()) };
}

pub struct Database {
    pub url: String,
}

struct Leftover {
    server: String,
    name: String,
}

impl Database {
    pub async fn create() -> Self {
        let server =
            std::env::var("TANUKI_TEST_DATABASE_URL").expect("TANUKI_TEST_DATABASE_URL names a server");
        let name = format!("tanuki_test_{}", Uuid::now_v7().simple());
        administer(&server, format!("CREATE DATABASE {name}")).await.unwrap();

        let mut url = url::Url::parse(&server).unwrap();
        url.set_path(&name);
        DROPPED_AFTER_THE_RUNTIME.with_borrow_mut(|leftovers| leftovers.push(Leftover { server, name }));
        Self { url: url.into() }
    }

    pub async fn migrated(migrations: &str) -> PgPool {
        let pool = PgPool::connect(&Self::create().await.url).await.unwrap();
        Migrator::new(Path::new(migrations)).await.unwrap().run(&pool).await.unwrap();
        pool
    }
}

impl Drop for Leftover {
    fn drop(&mut self) {
        let server = std::mem::take(&mut self.server);
        let statement = format!("DROP DATABASE {} WITH (FORCE)", self.name);
        let dropping = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
            runtime.block_on(administer(&server, statement)).map_err(std::io::Error::other)
        });

        if !matches!(dropping.join(), Ok(Ok(()))) {
            eprintln!("{} could not be dropped", self.name);
        }
    }
}

async fn administer(server: &str, statement: String) -> sqlx::Result<()> {
    let mut connection = PgConnection::connect(server).await?;
    sqlx::query(AssertSqlSafe(statement)).execute(&mut connection).await?;
    connection.close().await
}

pub fn settings(url: &str) -> Settings {
    serde_json::from_value(json!({ "database_url": url, "execution_concurrency": 4 })).unwrap()
}

pub async fn start(url: &str, assemble: impl Fn(Tanuki) -> Tanuki) -> Running {
    let tanuki = || assemble(Tanuki::new(settings(url)).unwrap());
    tanuki().migrate().await.unwrap();
    tanuki().start().await.unwrap()
}

pub fn scope(running: &Running) -> Scope {
    Scope::open(running.context.container.clone(), None)
}

pub async fn create_bot(running: &Running, name: &str, owner: &str) -> Bot {
    let scope = scope(running);
    let owner = scope.get::<dyn Identities>().await.unwrap().ensure_user(owner).await.unwrap();
    let draft =
        json!({ "name": name, "description": "A bot made for a test", "soul": "You are a test bot." });
    let draft = serde_json::from_value(draft).unwrap();

    let bot = scope.get::<dyn Bots>().await.unwrap().create(draft, owner.id).await.unwrap();
    scope.db().commit().await.unwrap();
    bot
}

pub async fn emit(running: &Running, event: impl Emit) -> Uuid {
    let scope = scope(running);
    let envelope = scope.events().emit(event).await.unwrap();
    scope.db().commit().await.unwrap();
    envelope.id
}

pub async fn wait_for(running: &Running, key: &str) -> Occurrence {
    let waited = tokio::time::timeout(Duration::from_secs(40), async {
        loop {
            if let Some(event) = running.log().find(scope(running).db(), key).await.unwrap() {
                return event;
            }

            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    });
    waited.await.unwrap_or_else(|_| panic!("{key} never arrived"))
}

pub async fn request_turn(running: &Running, bot: &Bot, room: &str, private: bool) -> Occurrence {
    let message = RoomMessageReceived { room: room.to_owned(), private };
    let requested = message.request(bot.id, Uuid::nil());
    let origin_event_id = emit(running, message).await;
    let requested = BotTurnRequested { turn: Turn { origin_event_id, ..requested.turn }, ..requested };

    let id = emit(running, requested).await;
    scope(running).events().get(id).await.unwrap().unwrap()
}

pub fn bot(name: &str) -> Bot {
    Bot {
        id: Uuid::now_v7(),
        name: name.to_owned(),
        display_name: name.to_owned(),
        description: "A bot made for a test".to_owned(),
        soul: "You are a test bot.".to_owned(),
        model_id: None,
        tools: Vec::new().into(),
        config: serde_json::from_value(json!({})).unwrap(),
        avatar: tanuki::avatars::default_for(name).into(),
        open_to_everyone: false,
        can_join_teams: true,
        created_at: utc_now(),
        updated_at: utc_now(),
    }
}

pub fn tool_context(scope: &Scope, bot: &Bot, memory_actor_id: &str) -> ToolContext {
    ToolContext {
        bot: Arc::new(bot.clone()),
        session_id: Uuid::now_v7().simple().to_string(),
        actor_id: "tester".to_owned(),
        memory_actor_id: memory_actor_id.to_owned(),
        initiator_user_id: None,
        participants: Participants::new(None),
        origin: None,
        origin_plugin: None,
        connected: Arc::default(),
        events: scope.events().clone(),
        workspace: None,
        operation_id: None,
        workflow_id: None,
    }
}
