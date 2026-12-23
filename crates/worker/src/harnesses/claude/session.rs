use serde_json::{Value, json};
use tokio::process::Command;

use crate::harnesses::claude::PROGRAM;
use crate::harnesses::claude::messages::{
    AssistantMessage, Block, ControlRequest, ControlResponse, HookInput, Incoming, ResultMessage, StreamEvent,
};
use crate::harnesses::native::{JsonLines, NativeError};

const INITIALIZE: &str = "initialize";
const INTERRUPT: &str = "interrupt";
const STEERING_HOOKS: [&str; 2] = ["PostToolUse", "PostToolUseFailure"];

pub enum Event {
    Assistant { message: AssistantMessage, delegated: bool },
    ToolResults(Vec<Block>),
    Stream(StreamEvent),
    Hook { request: String, input: HookInput },
    Finished(ResultMessage),
}

pub struct Session {
    process: JsonLines,
}

impl Session {
    pub async fn start(command: Command, skills: &[String], steerable: bool) -> Result<Self, NativeError> {
        let mut session = Self { process: JsonLines::start(PROGRAM, command)? };
        session.initialize(skills, steerable).await?;

        let farewell = control_request(INTERRUPT, json!({"subtype": INTERRUPT}));
        session.process.say_when_dropped(&farewell)?;
        Ok(session)
    }

    pub async fn ask(&mut self, text: &str) -> Result<(), NativeError> {
        let message = json!({
            "type": "user",
            "message": {"role": "user", "content": text},
            "parent_tool_use_id": null,
            "session_id": "default",
        });
        Ok(self.process.write(&message).await?)
    }

    pub async fn next(&mut self) -> Result<Event, NativeError> {
        loop {
            match self.process.read().await? {
                Incoming::Assistant { message, parent_tool_use_id: parent } => {
                    return Ok(Event::Assistant { message, delegated: parent.is_some() });
                }
                Incoming::User { message, parent_tool_use_id: None } => {
                    return Ok(Event::ToolResults(message.blocks()));
                }
                Incoming::StreamEvent { event, parent_tool_use_id: None } => {
                    return Ok(Event::Stream(event));
                }
                Incoming::Result(result) => return Ok(Event::Finished(result)),
                Incoming::ControlRequest {
                    request_id: request,
                    request: ControlRequest::HookCallback { input },
                } => return Ok(Event::Hook { request, input }),
                Incoming::ControlRequest { request_id, .. } => self.deny(&request_id).await?,
                Incoming::User { .. }
                | Incoming::StreamEvent { .. }
                | Incoming::ControlResponse { .. }
                | Incoming::Other => {}
            }
        }
    }

    pub async fn answer(&mut self, request: &str, answer: Value) -> Result<(), NativeError> {
        self.respond(json!({"subtype": "success", "request_id": request, "response": answer})).await
    }

    pub async fn close(self) {
        self.process.close().await;
    }

    async fn initialize(&mut self, skills: &[String], steerable: bool) -> Result<(), NativeError> {
        let hooks: serde_json::Map<String, Value> = STEERING_HOOKS
            .into_iter()
            .filter(|_| steerable)
            .map(|hook| (hook.to_owned(), json!([{"matcher": null, "hookCallbackIds": [hook]}])))
            .collect();
        let request = json!({"subtype": INITIALIZE, "hooks": hooks, "skills": skills});
        self.process.write(&control_request(INITIALIZE, request)).await?;

        loop {
            match self.process.read().await? {
                Incoming::ControlResponse { response: ControlResponse::Success { request_id } }
                    if request_id == INITIALIZE =>
                {
                    return Ok(());
                }
                Incoming::ControlResponse { response: ControlResponse::Error { request_id } }
                    if request_id == INITIALIZE =>
                {
                    return Err(NativeError::Rejected { program: PROGRAM, method: INITIALIZE });
                }
                _ => {}
            }
        }
    }

    async fn deny(&mut self, request: &str) -> Result<(), NativeError> {
        self.respond(json!({"subtype": "error", "request_id": request, "error": "Request denied"})).await
    }

    async fn respond(&mut self, response: Value) -> Result<(), NativeError> {
        let message = json!({"type": "control_response", "response": response});
        Ok(self.process.write(&message).await?)
    }
}

fn control_request(identifier: &str, request: Value) -> Value {
    json!({"type": "control_request", "request_id": identifier, "request": request})
}
