use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::Duration;

use serde_json::{Value, json};
use sqlx::types::Json;
use sqlx::{query_as, query_scalar};
use tanuki::axum::body::Body;
use tanuki::axum::extract::Request;
use tanuki::axum::http::StatusCode;
use tanuki::prelude::*;
use tanuki::protocol::{CALL_ID_META, HarnessMessage, HarnessResult, MessageRole, TurnUsage};
use tanuki::schema::access::TurnInitiator;
use tanuki::schema::bot::{BotConfig, BotCreate};
use tanuki::schema::subscription::{SubscriptionCreate, SubscriptionFilter};
use tanuki::schema::turn::TurnInput;
use tanuki::services::{Author, Bots, Identities, Subscriptions};
use tanuki::settings::Settings;
use tanuki::turn::HarnessTurn;
use tanuki_core::engine::Shutdown;
use tanuki_core::{Running, Tanuki};
use tower::ServiceExt;

use crate::{Database, scope, settings};

pub const SECRET_KEY: &str = "a rehearsal key that is long enough";
pub const SCRIPTED: &str = "scripted";
pub const ADMIN: &str = "admin@example.org";

const MODEL: &str = "scripted:model";
const PATIENCE: Duration = Duration::from_secs(30);

type Script = dyn Fn(&HarnessTurn) -> Option<String> + Send + Sync;

#[derive(Debug, thiserror::Error, Failure)]
#[error("the script failed this turn")]
#[failure(permanent)]
struct ScriptedFailure;

#[plugin("scripted", roles(Runtime, TurnSource))]
#[derive(Clone)]
struct ScriptedRuntime {
    answer: Arc<Script>,
}

impl Load for ScriptedRuntime {
    fn load() -> Result<Self> {
        Ok(Self { answer: Arc::new(|turn| echo(&turn.text)) })
    }
}

impl Plugin for ScriptedRuntime {}

#[async_trait]
impl Runtime for ScriptedRuntime {
    fn models(&self) -> Vec<ModelChoice> {
        vec![ModelChoice {
            model_id: "model".to_owned(),
            name: "Scripted".to_owned(),
            summary: String::new(),
            best_for: String::new(),
            alternatives: Vec::new(),
            deprecated: false,
        }]
    }

    async fn dispatch(&self, turn: &HarnessTurn) -> Result<HarnessResult> {
        let output = (self.answer)(turn).ok_or(ScriptedFailure)?;
        turn.journal.resume(0);

        if turn.sends_messages && !output.is_empty() {
            say(turn, &output).await?;
        }

        let usage = TurnUsage { requests: 1, ..TurnUsage::default() };
        let messages = vec![
            HarnessMessage::text(MessageRole::Request, &turn.text),
            HarnessMessage::text(MessageRole::Response, &output),
        ];
        Ok(HarnessResult { output, usage, messages, state: Value::Null })
    }
}

#[async_trait]
impl TurnSource for ScriptedRuntime {
    async fn compose_turn(&self, _: &Scope, _: &Occurrence, _: &Bot) -> Result<Option<TurnInput>> {
        Ok(Some(TurnInput::new("", "Hello")))
    }

    async fn initiator(&self, _: &Scope, _: &Occurrence) -> Result<Option<TurnInitiator>> {
        Ok(None)
    }
}

pub async fn say(turn: &HarnessTurn, text: &str) -> Result<String> {
    call(turn, "send_message", json!({ "text": text, "end_turn": true })).await
}

pub async fn call(turn: &HarnessTurn, tool: &str, arguments: Value) -> Result<String> {
    let mut hasher = DefaultHasher::new();
    arguments.to_string().hash(&mut hasher);

    let request = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": tool,
            "_meta": { CALL_ID_META: format!("{tool}-{:x}", hasher.finish()) },
            "arguments": arguments,
        },
    });
    let answer = turn.tools.answer(serde_json::from_value(request)?).await?;
    Ok(serde_json::to_string(&answer)?)
}

pub fn echo(text: &str) -> Option<String> {
    Some(format!("You said: {text}"))
}

pub struct Rehearsal {
    pub running: Running,
    started: Uuid,
    _database: Database,
}

impl Rehearsal {
    pub async fn start(answer: fn(&str) -> Option<String>, assemble: impl Fn(Tanuki) -> Tanuki) -> Self {
        Self::perform(move |turn| answer(&turn.text), assemble).await
    }

    pub async fn perform(
        answer: impl Fn(&HarnessTurn) -> Option<String> + Send + Sync + 'static,
        assemble: impl Fn(Tanuki) -> Tanuki,
    ) -> Self {
        Self::configured(|_| (), answer, assemble).await
    }

    pub async fn configured(
        configure: impl Fn(&mut Settings),
        answer: impl Fn(&HarnessTurn) -> Option<String> + Send + Sync + 'static,
        assemble: impl Fn(Tanuki) -> Tanuki,
    ) -> Self {
        let database = Database::create().await;
        let runtime = ScriptedRuntime { answer: Arc::new(answer) };
        let tanuki = || {
            let mut settings = settings(&database.url);
            settings.admin_emails = vec![ADMIN.to_owned()];
            settings.default_model_id = Some(MODEL.to_owned());
            settings.secret_key = Some(SECRET_KEY.into());
            configure(&mut settings);
            assemble(Tanuki::new(settings).unwrap().plugin(runtime.clone()))
        };

        tanuki().migrate().await.unwrap();
        let running = tanuki().start().await.unwrap();
        Self { running, started: Uuid::now_v7(), _database: database }
    }

    pub async fn add_bot(&self, name: &str) -> Bot {
        let scope = scope(&self.running);
        let owner = scope.get::<dyn Identities>().await.unwrap().ensure_user(ADMIN).await.unwrap();
        let draft = BotCreate {
            name: name.parse().unwrap(),
            display_name: None,
            description: "Rehearses a plugin".parse().unwrap(),
            soul: "Be brief.".parse().unwrap(),
            model_id: None,
            tools: Vec::new(),
            config: BotConfig::default(),
            avatar: None,
            can_join_teams: true,
        };

        let bot = scope.get::<dyn Bots>().await.unwrap().create(draft, owner.id).await.unwrap();
        scope.db().commit().await.unwrap();
        bot
    }

    pub async fn subscribe(&self, bot: &Bot, event: &Kind) {
        let draft = SubscriptionCreate {
            event_type: event.name.parse().unwrap(),
            filter: SubscriptionFilter::default(),
            instruction: None,
            delivery: TurnDelivery::Origin,
            expires_at: None,
        };

        let scope = scope(&self.running);
        let subscriptions = scope.get::<dyn Subscriptions>().await.unwrap();
        subscriptions.subscribe(bot, draft, &Author::system("rehearsal")).await.unwrap();
        scope.db().commit().await.unwrap();
    }

    pub async fn deliver(&self, request: Request<Body>) -> StatusCode {
        self.running.router.clone().oneshot(request).await.unwrap().status()
    }

    pub async fn settle(&self) -> Vec<Occurrence> {
        let settled = tokio::time::timeout(PATIENCE, async {
            while self.busy().await {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        });
        settled.await.expect("a hook is still running or waiting to retry");

        let find = "SELECT type, payload FROM events WHERE id > $1 ORDER BY id";
        let found: Vec<(String, Json<_>)> =
            query_as(find).bind(self.started).fetch_all(scope(&self.running).db()).await.unwrap();
        found.into_iter().map(|(kind, Json(body))| self.running.log().parse(&kind, body).unwrap()).collect()
    }

    pub async fn stop(self) {
        self.running.stop(Shutdown::Drained).await;
    }

    async fn busy(&self) -> bool {
        let find = "SELECT EXISTS (SELECT 1 FROM event_reactions WHERE event_id > $1 AND failure_id IS NULL)";
        query_scalar(find).bind(self.started).fetch_one(scope(&self.running).db()).await.unwrap()
    }
}
