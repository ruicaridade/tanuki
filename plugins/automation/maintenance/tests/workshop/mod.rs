use std::time::Duration;

use serde_json::{Value, json};
use tanuki::axum::body::{Body, to_bytes};
use tanuki::axum::extract::Request;
use tanuki::axum::http::request::Parts;
use tanuki::axum::http::{Method, StatusCode};
use tanuki::hooks::Owner;
use tanuki::prelude::*;
use tanuki::schema::identity::VerifiedIdentity;
use tanuki::schema::workflow::{CodeIsolation, WorkflowCodePolicy, WorkflowStepRun};
use tanuki::services::{Commands, Identities};
use tanuki::tool::{Participants, ToolOutput};
use tanuki::turn::HarnessTurn;
use tanuki_maintenance::Maintenance;
use tanuki_schedules::Schedules;
use tanuki_testing::rehearsal::{ADMIN, Rehearsal};
use tanuki_testing::{emit, scope, tool_context, wait_for};
use tanuki_workflows::Workflows;
use tower::ServiceExt;

const EMAIL_HEADER: &str = "x-email";
const PATIENCE: Duration = Duration::from_secs(40);
const PAUSE: Duration = Duration::from_millis(100);
pub const CODE: WorkflowCodePolicy =
    WorkflowCodePolicy { isolation: CodeIsolation::Local, network: true, timeout_seconds: 30 };

#[event("bikes.capacity.measured", is(PersonalEvent), trigger_fields(free))]
pub struct CapacityMeasured {
    pub user_id: Uuid,
    pub free: u32,
}

#[plugin("bikes", roles(IdentitySource, Sandbox))]
#[derive(Default)]
struct Bikes;

impl Plugin for Bikes {}

#[async_trait]
impl IdentitySource for Bikes {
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
impl Sandbox for Bikes {
    fn workflow_code(&self) -> Option<WorkflowCodePolicy> {
        Some(CODE)
    }

    async fn workflow_workspace(&self, _: &Scope) -> Result<Box<dyn Commands>> {
        panic!("these tests run no code")
    }
}

pub struct Workshop {
    pub rehearsal: Rehearsal,
    pub bot: Bot,
    pub admin: User,
}

impl Workshop {
    pub async fn open(answer: fn(&HarnessTurn) -> Option<String>) -> Self {
        let rehearsal = Rehearsal::perform(answer, |tanuki| {
            tanuki.plugin(Bikes).plugin(Schedules).plugin(Workflows::default()).plugin(Maintenance::default())
        });
        let rehearsal = rehearsal.await;
        let bot = rehearsal.add_bot("mechanic").await;

        let scope = scope(&rehearsal.running);
        let admin = scope.get::<dyn Identities>().await.unwrap().ensure_user(ADMIN).await.unwrap();
        Self { rehearsal, bot, admin }
    }

    pub async fn send(&self, method: Method, path: &str, body: Value) -> (StatusCode, Value) {
        let request = Request::builder().method(method).uri(path).header(EMAIL_HEADER, ADMIN);
        let request = request.header("content-type", "application/json").body(Body::from(body.to_string()));

        let response = self.rehearsal.running.router.clone().oneshot(request.unwrap()).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap_or_default())
    }

    pub async fn get(&self, path: &str) -> Value {
        let (status, body) = self.send(Method::GET, path, Value::Null).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        body
    }

    pub async fn save(&self, event_type: &str, steps: Value) -> Uuid {
        let workflow = json!({
            "title": "Bike alert",
            "graph": { "steps": steps },
            "subscription": { "event_type": event_type, "delivery": "none", "filter": {} },
        });
        let path = "/plugins/workflows/bots/mechanic";
        let (status, saved) = self.send(Method::POST, path, workflow).await;
        assert_eq!(status, StatusCode::CREATED, "{saved}");
        read_id(&saved["subscription"]["id"])
    }

    pub async fn schedule(&self, run_at: &str) -> Uuid {
        let timer = json!({ "run_at": run_at, "instruction": "Run once" });
        let (status, saved) = self.send(Method::POST, "/plugins/schedules/bots/mechanic", timer).await;
        assert_eq!(status, StatusCode::CREATED, "{saved}");
        read_id(&saved["subscription_id"])
    }

    pub async fn ask(&self, request: &str, tool: &str, arguments: Value) -> Value {
        let message = ApiMessageReceived {
            user_id: self.admin.id,
            bot_id: self.bot.id,
            session_id: "repair".to_owned(),
            text: request.to_owned(),
            audience: MessageAudience::default(),
        };
        let conversation_key = message.conversation_key();
        let origin_event_id = self.emit(message).await;

        let turn = BotTurnRequested {
            turn: Turn {
                bot_id: self.bot.id,
                origin_event_id,
                origin_plugin: None,
                conversation_key,
                delivery: TurnDelivery::Origin,
                initiator_user_id: Some(self.admin.id),
                task_id: None,
                team_id: None,
            },
            background: false,
            isolated: false,
            subscription_id: None,
            actor_id: self.admin.actor_id(),
            memory_actor_id: "private".to_owned(),
            instruction: None,
            finished_batch_id: None,
            team_message_id: None,
        };
        let running = &self.rehearsal.running;
        let scope = Scope::open(running.context.container.clone(), Some(turn.into_occurrence()));
        let context = ToolContext {
            initiator_user_id: Some(self.admin.id),
            participants: Participants::new(Some(self.admin.id)),
            ..tool_context(&scope, &self.bot, "private")
        };

        let turns = running.context.registry.plugins().iter().map(|plugin| plugin.turn(&scope, &context));
        for turn in turns {
            for toolset in turn.await.unwrap().tools {
                if toolset.specs().iter().all(|spec| spec.name != tool) {
                    continue;
                }

                let ToolOutput::Text(answer) = toolset.call(&context, tool, arguments).await.unwrap() else {
                    panic!("{tool} answered with an image");
                };
                scope.db().commit().await.unwrap();
                return serde_json::from_str(&answer).unwrap();
            }
        }

        panic!("{tool} isn't offered")
    }

    pub async fn emit(&self, event: impl Emit) -> Uuid {
        emit(&self.rehearsal.running, event).await
    }

    pub async fn wait_for<E: Event>(&self, key: &str) -> On<E> {
        wait_for(&self.rehearsal.running, key).await.on().unwrap()
    }

    pub async fn find(&self, key: &str) -> Option<Occurrence> {
        let running = &self.rehearsal.running;
        running.log().find(scope(running).db(), key).await.unwrap()
    }

    pub async fn recovery(&self, workflow_id: Uuid, reached: impl Fn(&Value) -> bool) -> Value {
        let path = format!("/plugins/maintenance/{workflow_id}/recovery");
        let mut found = Value::Null;
        let waited = tokio::time::timeout(PATIENCE, async {
            while !reached(&found) {
                tokio::time::sleep(PAUSE).await;
                found = self.get(&path).await;
            }
        });

        let waited = waited.await;
        assert!(waited.is_ok(), "the recovery stopped at {found:#}");
        found
    }

    pub async fn outcome<E: Event>(&self, workflow_id: Uuid, run_id: Uuid, step_id: &str) -> On<E> {
        let step = WorkflowStepRun { workflow_id, run_id, step_id: step_id.parse().unwrap() };
        self.wait_for(&step.key(E::NAME)).await
    }

    pub async fn notifications(&self) -> Vec<String> {
        let found = self.get("/plugins/workflows/notifications").await;
        let text = |notification: &Value| notification["text"].as_str().unwrap().to_owned();
        found.as_array().unwrap().iter().map(text).collect()
    }
}

pub fn read_id(value: &Value) -> Uuid {
    value.as_str().unwrap().parse().unwrap()
}
