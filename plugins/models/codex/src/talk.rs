use std::collections::HashMap;
use std::time::Duration;

use base64::prelude::{BASE64_STANDARD, Engine};
use serde_json::{Value, json};
use tanuki_provider::programs::{Input, Opening, Part, Reply, Stay, Talk};
use tanuki_provider::{AssistantContent, ModelError, ThinkingLevel, Usage, Uuid, async_trait};
use tempfile::TempDir;
use tokio::fs;
use tokio::process::Command;
use tokio::time::timeout;

use crate::failures::{failure, signed_out};
use crate::server::{Message, Server, refused};
use crate::tools::{Tools, result};

const MORE_CALLS_WITHIN: Duration = Duration::from_millis(300);

pub struct CodexTalk {
    server: Server,
    folder: TempDir,
    tools: Tools,
    thread: String,
    turn: Option<String>,
    effort: Option<ThinkingLevel>,
    open: HashMap<String, Value>,
}

#[derive(Default)]
struct Step {
    reply: Reply,
    calls: Vec<AssistantContent>,
    has_ended: bool,
}

impl CodexTalk {
    pub async fn start(
        command: Command,
        folder: TempDir,
        opening: &Opening,
        stay: Stay,
    ) -> Result<Self, ModelError> {
        let mut server = Server::start(command, stay).await?;
        if !server.is_signed_in().await? {
            return Err(signed_out());
        }

        let tools = Tools::new(&opening.tools);
        let thread = json!({
            "model": opening.model,
            "cwd": folder.path(),
            "approvalPolicy": "never",
            "sandbox": "read-only",
            "baseInstructions": opening.instructions,
            "developerInstructions": "",
            "dynamicTools": tools.described(),
            "ephemeral": true,
        });
        let started = server.ask("thread/start", thread).await?;
        let thread = started["thread"]["id"].as_str().map(str::to_owned).ok_or_else(unnamed)?;
        let effort = opening.thinking.clone();

        Ok(Self { server, folder, tools, thread, turn: None, effort, open: HashMap::new() })
    }

    async fn tell(&mut self, input: Input) -> Result<(), ModelError> {
        if !input.parts.is_empty() {
            let written = self.write_out(input.parts).await?;

            match &self.turn {
                Some(turn) => {
                    let steer = json!({ "threadId": self.thread, "expectedTurnId": turn, "input": written });
                    self.server.ask("turn/steer", steer).await?;
                }
                None => {
                    let start = json!({ "threadId": self.thread, "input": written, "effort": self.effort });
                    let started = self.server.ask("turn/start", start).await?;
                    self.turn = Some(started["turn"]["id"].as_str().ok_or_else(unnamed)?.to_owned());
                }
            }
        }

        for answer in input.answers {
            if let Some(request) = self.open.remove(&answer.call) {
                self.server.answer(&request, result(&answer)).await?;
            }
        }
        Ok(())
    }

    async fn write_out(&self, parts: Vec<Part>) -> Result<Vec<Value>, ModelError> {
        let mut written = Vec::new();

        for part in parts {
            written.push(match part {
                Part::Text(text) => json!({ "type": "text", "text": text, "text_elements": [] }),
                Part::Image { media_type, data } => {
                    let image = BASE64_STANDARD.decode(data).map_err(unreadable)?;
                    let kind = match media_type.as_str() {
                        "image/jpeg" => "jpg",
                        "image/gif" => "gif",
                        "image/webp" => "webp",
                        _ => "png",
                    };
                    let path = self.folder.path().join(format!("{}.{kind}", Uuid::new_v4()));
                    fs::write(&path, image).await.map_err(unreadable)?;
                    json!({ "type": "localImage", "path": path })
                }
            });
        }
        Ok(written)
    }

    async fn read(&mut self, message: Message, step: &mut Step) -> Result<(), ModelError> {
        let Message { id, method, params, error, .. } = message;
        let Some(method) = method else {
            return error.map_or(Ok(()), |error| Err(refused("a request", &error)));
        };

        if let Some(request) = id {
            let call = if method == "item/tool/call" { self.tools.read_call(&params) } else { None };
            let Some((id, call)) = call else {
                return self.server.decline(&request).await;
            };
            self.open.insert(id, request);
            step.calls.push(call);
            return Ok(());
        }

        match method.as_str() {
            "thread/tokenUsage/updated" => step.reply.usage += usage(&params["tokenUsage"]["last"]),
            "item/completed" if params["item"]["type"] == "agentMessage" => {
                let text = params["item"]["text"].as_str().unwrap_or_default();
                step.reply.content.push(AssistantContent::text(text));
            }
            "turn/completed" => {
                self.turn = None;
                step.has_ended = true;
                if params["turn"]["status"] != "completed" {
                    return Err(failure(&params["turn"]));
                }
            }
            _ => {}
        }
        Ok(())
    }
}

#[async_trait]
impl Talk for CodexTalk {
    async fn ask(&mut self, input: Input) -> Result<Reply, ModelError> {
        self.tell(input).await?;
        let mut step = Step::default();

        while !step.has_ended {
            let message = if step.calls.is_empty() {
                self.server.next().await?
            } else {
                match timeout(MORE_CALLS_WITHIN, self.server.next()).await {
                    Ok(message) => message?,
                    Err(_) => break,
                }
            };
            self.read(message, &mut step).await?;
        }

        step.reply.content.append(&mut step.calls);
        Ok(step.reply)
    }
}

fn usage(counted: &Value) -> Usage {
    let count = |name: &str| counted[name].as_u64();

    Usage {
        input_tokens: count("inputTokens").or(Some(0)),
        cache_read_tokens: count("cachedInputTokens"),
        cache_write_tokens: None,
        output_tokens: count("outputTokens").or(Some(0)),
    }
}

fn unnamed() -> ModelError {
    ModelError::Disconnected("it answered without an ID".to_owned())
}

fn unreadable(error: impl std::error::Error) -> ModelError {
    ModelError::Refused(format!("An image in the conversation can't be read: {error}"))
}
