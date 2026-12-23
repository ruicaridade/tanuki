use std::ops::RangeInclusive;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::{DefaultBodyLimit, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use tanuki_protocol::{EnvironmentKind, WorkflowCommand, WorkflowOutput};
use tokio::time::timeout;
use tracing::warn;

use super::{Invocation, Outcome};
use crate::channel::{Channel, http_client};
use crate::error::{Result, WorkerError};
use crate::harnesses::{PortableHarness, run_monitored};
use crate::worker::time_limit;
use crate::workspaces::code_interpreter::quoted;
use crate::workspaces::{CodeInterpreter, WorkspaceProvider};

const LARGEST_INVOCATION: usize = 100 * 1024 * 1024;
const COMMAND_SECONDS: RangeInclusive<u32> = 1..=600;

pub struct AgentCoreHost {
    harness: Box<dyn PortableHarness>,
    base_url: String,
    workflow: Option<CodeInterpreter>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Request {
    Turn(Box<Invocation>),
    Workflow(WorkflowCommand),
}

impl AgentCoreHost {
    pub fn new(harness: impl PortableHarness + 'static, base_url: impl Into<String>) -> Self {
        Self {
            harness: Box::new(harness),
            base_url: base_url.into(),
            workflow: None,
        }
    }

    pub fn with_workflow(self, interpreter: CodeInterpreter) -> Self {
        Self {
            workflow: Some(interpreter),
            ..self
        }
    }

    pub fn application(self) -> Router {
        Router::new()
            .route("/ping", get(ping))
            .route("/invocations", post(invoke))
            .layer(DefaultBodyLimit::max(LARGEST_INVOCATION))
            .with_state(Arc::new(self))
    }

    fn accepts(&self, invocation: &Invocation) -> bool {
        let placement = invocation.assignment.placement;

        placement.environment == EnvironmentKind::AgentCore && self.harness.supports(placement)
    }

    async fn turn(&self, invocation: Invocation) -> Result<Outcome> {
        let Invocation { assignment, sequence } = invocation;
        let limit = time_limit(&assignment)?;
        let endpoint = format!(
            "{}/plugins/{}",
            self.base_url.trim_end_matches('/'),
            assignment.runtime
        );
        let channel = Channel::new(http_client()?, &endpoint, assignment, sequence);

        let result = timeout(limit, run_monitored(self.harness.as_ref(), &channel))
            .await
            .map_err(|_| WorkerError::TimedOut)??;
        Ok(Outcome {
            result,
            sequence: channel.sequence().await,
        })
    }
}

async fn ping() -> Json<Value> {
    Json(json!({"status": "Healthy"}))
}

async fn invoke(State(host): State<Arc<AgentCoreHost>>, Json(request): Json<Request>) -> Response {
    match request {
        Request::Turn(invocation) if host.accepts(&invocation) => answered(host.turn(*invocation).await),
        Request::Workflow(command) if !COMMAND_SECONDS.contains(&command.timeout) => {
            StatusCode::UNPROCESSABLE_ENTITY.into_response()
        }
        Request::Workflow(command) if command.offline => match &host.workflow {
            Some(interpreter) if interpreter.offline() => answered(run(interpreter, &command).await),
            _ => StatusCode::FORBIDDEN.into_response(),
        },
        _ => StatusCode::FORBIDDEN.into_response(),
    }
}

async fn run(interpreter: &CodeInterpreter, command: &WorkflowCommand) -> Result<WorkflowOutput> {
    let words: Vec<String> = command.command.iter().map(|word| quoted(word)).collect();
    let limit = Duration::from_secs(command.timeout.into());
    let sandbox = interpreter.sandbox();

    let output = sandbox.run(&words.join(" "), Some(limit)).await;
    sandbox.stop().await;

    let output = output?;
    Ok(WorkflowOutput {
        exit_code: output.code,
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

fn answered<Answer: serde::Serialize>(outcome: Result<Answer>) -> Response {
    match outcome {
        Ok(answer) => Json(answer).into_response(),
        Err(error) => {
            warn!(%error, "the invocation failed");
            StatusCode::INTERNAL_SERVER_ERROR.into_response()
        }
    }
}
