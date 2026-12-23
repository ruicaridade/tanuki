use std::sync::Arc;
use std::time::Duration;

use aws_sdk_bedrockagentcore::Client;
use aws_sdk_bedrockagentcore::config::Config;
use aws_sdk_bedrockagentcore::config::retry::RetryConfig;
use aws_sdk_bedrockagentcore::error::{DisplayErrorContext, ProvideErrorMetadata, SdkError};
use aws_sdk_bedrockagentcore::types::{
    CodeInterpreterResult, CodeInterpreterSessionStatus, CodeInterpreterStreamOutput, ToolArguments, ToolName,
};
use tokio::runtime::Handle;
use tokio::sync::Mutex;
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use super::frame::{CommandOutput, framed, killing, parsed};
use crate::workspaces::WorkspaceError;

const SESSION_SECONDS: i32 = 3600;
const MISSING_RESOURCE: &str = "ResourceNotFoundException";
const TIMED_OUT: i32 = 124;
const GRACE: Duration = Duration::from_secs(30);
const WATCH: Duration = Duration::from_secs(5);

#[derive(Clone)]
pub struct Sandbox(Arc<Session>);

struct Session {
    client: Client,
    identifier: String,
    started: Mutex<Option<String>>,
}

impl Sandbox {
    pub fn new(client: Client, identifier: String) -> Self {
        Self(Arc::new(Session {
            client,
            identifier,
            started: Mutex::new(None),
        }))
    }

    pub async fn run(&self, script: &str, limit: Option<Duration>) -> Result<CommandOutput, WorkspaceError> {
        let marker = format!("${{TMPDIR:-/tmp}}/tanuki-{}", Uuid::now_v7().simple());
        let command = framed(script, limit, &marker);
        let session = self.0.start().await?;

        let mut unfinished = Unfinished {
            sandbox: self.0.clone(),
            session: session.clone(),
            marker: Some(marker),
        };
        let execution = self.0.watched(&session, &command);
        let output = match limit {
            Some(limit) => timeout(limit + GRACE, execution)
                .await
                .map_err(|_| WorkspaceError::TimedOut(limit.as_secs()))?,
            None => execution.await,
        };
        unfinished.marker = None;

        let output = parsed(&output?).ok_or(WorkspaceError::NoResult)?;
        match limit {
            Some(limit) if output.code == TIMED_OUT => Err(WorkspaceError::TimedOut(limit.as_secs())),
            _ => Ok(output),
        }
    }

    pub async fn stop(&self) {
        if let Some(session) = self.0.started.lock().await.take() {
            stop(self.0.client.clone(), self.0.identifier.clone(), session).await;
        }
    }
}

impl Session {
    async fn start(&self) -> Result<String, WorkspaceError> {
        let mut started = self.started.lock().await;
        if let Some(session) = started.as_ref() {
            return Ok(session.clone());
        }

        let session = self
            .client
            .start_code_interpreter_session()
            .code_interpreter_identifier(&self.identifier)
            .session_timeout_seconds(SESSION_SECONDS)
            .send()
            .await
            .map_err(|error| WorkspaceError::Start(reason(&error)))?
            .session_id;

        Ok(started.insert(session).clone())
    }

    async fn watched(&self, session: &str, command: &str) -> Result<String, WorkspaceError> {
        tokio::select! {
            output = self.execute(session, command) => output,
            error = self.watch(session) => Err(error),
        }
    }

    async fn watch(&self, session: &str) -> WorkspaceError {
        loop {
            sleep(WATCH).await;

            let status = self
                .client
                .get_code_interpreter_session()
                .code_interpreter_identifier(&self.identifier)
                .session_id(session)
                .send()
                .await;
            match status {
                Ok(details) if details.status == Some(CodeInterpreterSessionStatus::Ready) => {}
                Ok(_) => return WorkspaceError::Gone,
                Err(error) => return failure(&error),
            }
        }
    }

    async fn execute(&self, session: &str, command: &str) -> Result<String, WorkspaceError> {
        let response = self
            .client
            .invoke_code_interpreter()
            .code_interpreter_identifier(&self.identifier)
            .session_id(session)
            .name(ToolName::ExecuteCommand)
            .arguments(ToolArguments::builder().command(command).build())
            .customize()
            .config_override(Config::builder().retry_config(RetryConfig::disabled()))
            .send()
            .await
            .map_err(|error| failure(&error))?;
        let mut events = response.stream;
        let mut texts = Vec::new();

        while let Some(event) = events.recv().await.map_err(|error| failure(&error))? {
            if let CodeInterpreterStreamOutput::Result(result) = event {
                texts.push(text(result));
            }
        }

        Ok(texts.join("\n"))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let (Some(session), Ok(runtime)) = (self.started.get_mut().take(), Handle::try_current()) {
            runtime.spawn(stop(self.client.clone(), self.identifier.clone(), session));
        }
    }
}

struct Unfinished {
    sandbox: Arc<Session>,
    session: String,
    marker: Option<String>,
}

impl Drop for Unfinished {
    fn drop(&mut self) {
        if let (Some(marker), Ok(runtime)) = (self.marker.take(), Handle::try_current()) {
            let (sandbox, session) = (self.sandbox.clone(), self.session.clone());
            runtime.spawn(async move { sandbox.execute(&session, &killing(&marker)).await.ok() });
        }
    }
}

async fn stop(client: Client, identifier: String, session: String) {
    client
        .stop_code_interpreter_session()
        .code_interpreter_identifier(identifier)
        .session_id(session)
        .send()
        .await
        .ok();
}

fn text(result: CodeInterpreterResult) -> String {
    let streams = result
        .structured_content
        .map(|content| [content.stdout, content.stderr])
        .unwrap_or_default();
    let blocks = result.content.into_iter().map(|block| block.text);

    streams
        .into_iter()
        .chain(blocks)
        .flatten()
        .collect::<Vec<String>>()
        .join("\n")
}

fn failure<Failure, Response>(error: &SdkError<Failure, Response>) -> WorkspaceError
where
    SdkError<Failure, Response>: ProvideErrorMetadata + std::error::Error,
{
    match error.code() {
        Some(MISSING_RESOURCE) => WorkspaceError::Gone,
        _ => WorkspaceError::Call(reason(error)),
    }
}

fn reason<Failure, Response>(error: &SdkError<Failure, Response>) -> String
where
    SdkError<Failure, Response>: ProvideErrorMetadata + std::error::Error,
{
    error
        .code()
        .map_or_else(|| DisplayErrorContext(error).to_string(), str::to_owned)
}
