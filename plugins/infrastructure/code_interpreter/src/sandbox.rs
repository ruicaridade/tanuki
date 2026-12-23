use std::time::Duration;

use aws_sdk_bedrockagentcore::types::{
    CodeInterpreterResult, CodeInterpreterSessionStatus, CodeInterpreterStreamOutput, ToolArguments, ToolName,
};
use aws_sdk_bedrockagentcore::{Client, Error as AwsError};
use tanuki::prelude::*;
use tanuki::services::{Command, CommandOutput, Commands, WorkspaceError};
use tokio::runtime::Handle;
use tokio::sync::Mutex;
use tokio::time::{sleep, timeout};

use crate::errors::{explained, failed, gone, timed_out};
use crate::frame::{framed, killing, parsed};

const TIMED_OUT: i32 = 124;
const QUOTED_CHARACTERS: usize = 500;
const GRACE: Duration = Duration::from_secs(30);
const WATCH: Duration = Duration::from_secs(5);

#[derive(Clone)]
pub struct Interpreter {
    client: Client,
    identifier: String,
    session_timeout: i32,
}

pub struct Sandbox {
    interpreter: Interpreter,
    session: Mutex<Option<String>>,
}

impl Interpreter {
    pub fn new(client: Client, identifier: String, session_timeout: i32) -> Self {
        Self { client, identifier, session_timeout }
    }

    pub fn sandbox(&self) -> Sandbox {
        Sandbox { interpreter: self.clone(), session: Mutex::default() }
    }

    async fn start(&self) -> Result<String, WorkspaceError> {
        let started = self
            .client
            .start_code_interpreter_session()
            .code_interpreter_identifier(&self.identifier)
            .session_timeout_seconds(self.session_timeout)
            .send()
            .await
            .map_err(|error| failed(format!("the sandbox session couldn't start ({})", explained(&error))))?;

        Ok(started.session_id)
    }

    async fn stop(&self, session: &str) {
        let _ = self
            .client
            .stop_code_interpreter_session()
            .code_interpreter_identifier(&self.identifier)
            .session_id(session)
            .send()
            .await;
    }

    async fn is_ready(&self, session: &str) -> bool {
        self.client
            .get_code_interpreter_session()
            .code_interpreter_identifier(&self.identifier)
            .session_id(session)
            .send()
            .await
            .is_ok_and(|found| found.status == Some(CodeInterpreterSessionStatus::Ready))
    }

    async fn watched(&self, session: &str, command: &str) -> Result<String, WorkspaceError> {
        let ended = async {
            loop {
                sleep(WATCH).await;

                if !self.is_ready(session).await {
                    return;
                }
            }
        };

        tokio::select! {
            output = self.execute(session, command) => output,
            () = ended => Err(gone(session)),
        }
    }

    async fn execute(&self, session: &str, command: &str) -> Result<String, WorkspaceError> {
        let refused = |error| refusal(session, error);
        let mut answer = self
            .client
            .invoke_code_interpreter()
            .code_interpreter_identifier(&self.identifier)
            .session_id(session)
            .name(ToolName::ExecuteCommand)
            .arguments(ToolArguments::builder().command(command).build())
            .send()
            .await
            .map_err(|error| refused(error.into()))?;
        let mut texts = Vec::new();

        while let Some(event) = answer.stream.recv().await.map_err(|error| refused(error.into()))? {
            if let CodeInterpreterStreamOutput::Result(result) = event {
                texts.push(text(result));
            }
        }

        Ok(texts.join("\n"))
    }
}

impl Sandbox {
    async fn session(&self) -> Result<String, WorkspaceError> {
        let mut session = self.session.lock().await;

        if let Some(session) = session.as_ref() {
            return Ok(session.clone());
        }

        Ok(session.insert(self.interpreter.start().await?).clone())
    }
}

#[async_trait]
impl Commands for Sandbox {
    async fn run(&self, command: Command) -> Result<CommandOutput> {
        let limit = command.timeout;
        let marker = format!("${{TMPDIR:-/tmp}}/tanuki-{}", Uuid::now_v7().simple());
        let script = framed(&command, &marker)?;
        let session = self.session().await?;

        let mut unfinished = Unfinished::new(&self.interpreter, &session, &marker);
        let execution = self.interpreter.watched(&session, &script);
        let output = match limit {
            Some(limit) => timeout(limit + GRACE, execution)
                .await
                .map_err(|_| timed_out(limit, String::new(), String::new()))?,
            None => execution.await,
        };
        unfinished.command = None;

        let output = output?;
        let result = parsed(&output).ok_or_else(|| {
            failed(format!("the sandbox returned no command result: {:?}", ending(&output)))
        })?;

        match limit {
            Some(limit) if result.exit_code == TIMED_OUT => {
                Err(timed_out(limit, result.stdout, result.stderr).into())
            }
            _ => Ok(result),
        }
    }

    async fn close(&self) -> Result {
        if let Some(session) = self.session.lock().await.take() {
            self.interpreter.stop(&session).await;
        }
        Ok(())
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let Some(session) = self.session.get_mut().take() else { return };
        let interpreter = self.interpreter.clone();

        in_background(async move { interpreter.stop(&session).await });
    }
}

struct Unfinished {
    interpreter: Interpreter,
    session: String,
    command: Option<String>,
}

impl Unfinished {
    fn new(interpreter: &Interpreter, session: &str, marker: &str) -> Self {
        Self { interpreter: interpreter.clone(), session: session.to_owned(), command: Some(killing(marker)) }
    }
}

impl Drop for Unfinished {
    fn drop(&mut self) {
        let Some(command) = self.command.take() else { return };
        let (interpreter, session) = (self.interpreter.clone(), std::mem::take(&mut self.session));

        in_background(async move {
            let _ = interpreter.execute(&session, &command).await;
        });
    }
}

fn refusal(session: &str, error: AwsError) -> WorkspaceError {
    match error {
        AwsError::ResourceNotFoundException(_) => gone(session),
        error => failed(format!("the sandbox call failed ({})", explained(&error))),
    }
}

fn in_background(work: impl Future<Output = ()> + Send + 'static) {
    if let Ok(runtime) = Handle::try_current() {
        runtime.spawn(work);
    }
}

fn ending(output: &str) -> &str {
    output.char_indices().rev().nth(QUOTED_CHARACTERS - 1).map_or(output, |(start, _)| &output[start..])
}

fn text(result: CodeInterpreterResult) -> String {
    let streams =
        result.structured_content.map(|content| [content.stdout, content.stderr]).unwrap_or_default();
    let blocks = result.content.into_iter().map(|block| block.text);

    streams.into_iter().chain(blocks).flatten().collect::<Vec<_>>().join("\n")
}
