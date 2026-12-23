use serde_json::Value;
use tanuki::axum::http::request::Parts;
use tanuki::hooks::Owner;
use tanuki::prelude::*;
use tanuki::protocol::{HarnessResult, TurnUsage};
use tanuki::schema::identity::VerifiedIdentity;
use tanuki::schema::workflow::{CodeIsolation, WorkflowCodePolicy};
use tanuki::services::{Command, CommandOutput, Commands};
use tanuki::turn::HarnessTurn;
use tempfile::TempDir;

pub const ANSWER: &str = "Draft";
pub const EMAIL_HEADER: &str = "x-email";

#[plugin("desk", roles(IdentitySource, Runtime, Sandbox))]
#[derive(Default)]
pub struct Desk;

impl Plugin for Desk {}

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

    async fn dispatch(&self, _turn: &HarnessTurn) -> Result<HarnessResult> {
        Ok(HarnessResult {
            output: ANSWER.to_owned(),
            usage: TurnUsage::ZERO,
            messages: Vec::new(),
            state: Value::Null,
        })
    }
}

#[async_trait]
impl Sandbox for Desk {
    fn workflow_code(&self) -> Option<WorkflowCodePolicy> {
        Some(WorkflowCodePolicy { isolation: CodeIsolation::Local, network: true, timeout_seconds: 30 })
    }

    async fn workflow_workspace(&self, _: &Scope) -> Result<Box<dyn Commands>> {
        Ok(Box::new(Folder(TempDir::new()?)))
    }
}

struct Folder(TempDir);

#[async_trait]
impl Commands for Folder {
    async fn run(&self, command: Command) -> Result<CommandOutput> {
        let (program, arguments) = command.arguments.split_first().unwrap();
        let output =
            tokio::process::Command::new(program).args(arguments).current_dir(self.0.path()).output().await?;

        Ok(CommandOutput {
            exit_code: output.status.code().unwrap(),
            stdout: String::from_utf8(output.stdout).unwrap(),
            stderr: String::from_utf8(output.stderr).unwrap(),
        })
    }
}
