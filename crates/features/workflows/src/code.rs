use std::borrow::Cow;
use std::io;
use std::time::Duration;

use tanuki::prelude::*;
use tanuki::schema::workflow::{WorkflowInput, WorkflowResult};
use tanuki::services::{Command, CommandOutput, WorkspaceError};
use tanuki::tracing::warn;

use crate::open_scope;
use crate::schema::{CodeStep, Language, RunnerOption, python};

const MAX_BYTES: usize = 65_536;

#[derive(Clone, Debug)]
pub struct WorkflowRunner {
    pub option: RunnerOption,
    pub command: Vec<String>,
    pub program: Cow<'static, str>,
}

impl WorkflowRunner {
    pub fn python() -> Self {
        Self {
            option: RunnerOption {
                language: python(),
                label: "Python 3".to_owned(),
                template: "def main(inputs):\n    return inputs[0][\"result\"]".to_owned(),
            },
            command: ["python3", "-I", "-c"].map(str::to_owned).into(),
            program: include_str!("runners/python.py").into(),
        }
    }

    fn arguments(&self, source: &str, inputs: String) -> Vec<String> {
        let script = [self.program.to_string(), source.to_owned(), inputs];
        self.command.iter().cloned().chain(script).collect()
    }
}

#[derive(Clone, Debug)]
pub struct Runners(Vec<WorkflowRunner>);

impl Default for Runners {
    fn default() -> Self {
        Self(vec![WorkflowRunner::python()])
    }
}

impl Runners {
    pub fn new(runners: Vec<WorkflowRunner>) -> Result<Self> {
        let repeated = runners.iter().enumerate().any(|(index, runner)| {
            runners[..index].iter().any(|other| other.option.language == runner.option.language)
        });

        if repeated {
            return Err(PluginError::registration("Each workflow language needs a unique runner.").into());
        }

        Ok(Self(runners))
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn options(&self) -> Vec<RunnerOption> {
        self.0.iter().map(|runner| runner.option.clone()).collect()
    }

    fn find(&self, language: &Language) -> Option<&WorkflowRunner> {
        self.0.iter().find(|runner| runner.option.language == *language)
    }
}

#[derive(Service)]
pub struct CodeExecutor {
    events: EventSink,
    context: Dep<Context>,
    runners: Dep<Runners>,
}

impl CodeExecutor {
    pub fn supports(&self, step: &CodeStep) -> bool {
        self.find_runner(step).is_some()
    }

    pub async fn run(&self, step: &CodeStep, inputs: &[WorkflowInput]) -> Result<Option<WorkflowResult>> {
        let inputs = serde_json::to_string(inputs)?;
        let Some((sandbox, runner)) = self.find_runner(step).filter(|_| inputs.len() <= MAX_BYTES) else {
            return Ok(None);
        };

        let command = Command {
            arguments: runner.arguments(&step.source, inputs),
            timeout: Some(Duration::from_secs(step.policy.timeout_seconds.into())),
            ..Command::default()
        };
        let output = match self.execute(sandbox, command).await {
            Err(error) if error.is::<WorkspaceError>() || error.is::<io::Error>() => {
                warn!(%error, "a workflow's code step failed");
                return Ok(None);
            }
            output => output?,
        };

        if output.exit_code != 0 || output.stdout.len() > MAX_BYTES {
            return Ok(None);
        }

        Ok(serde_json::from_str(&output.stdout).ok())
    }

    async fn execute(&self, sandbox: &dyn Sandbox, command: Command) -> Result<CommandOutput> {
        let scope = open_scope(&self.context, &self.events);
        let workspace = sandbox.workflow_workspace(&scope).await?;
        let output = workspace.run(command).await;
        workspace.close().await?;
        output
    }

    fn find_runner(&self, step: &CodeStep) -> Option<(&dyn Sandbox, &WorkflowRunner)> {
        let sandbox = self.context.registry.sandbox()?;
        let permitted = sandbox.workflow_code() == Some(step.policy);
        self.runners.find(&step.language).filter(|_| permitted).map(|runner| (sandbox, runner))
    }
}
