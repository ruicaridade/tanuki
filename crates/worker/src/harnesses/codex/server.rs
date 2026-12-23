use std::collections::VecDeque;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::process::Command;

use crate::harnesses::codex::PROGRAM;
use crate::harnesses::native::{JsonLines, NativeError};

const METHOD_NOT_FOUND: i32 = -32601;

#[derive(Serialize)]
struct Outgoing<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<u64>,
    method: &'a str,
    #[serde(skip_serializing_if = "Value::is_null")]
    params: Value,
}

#[derive(Deserialize)]
struct Incoming {
    id: Option<Value>,
    method: Option<String>,
    #[serde(default)]
    params: Value,
    result: Option<Value>,
}

pub struct Notification {
    pub method: String,
    pub params: Value,
}

pub struct Server {
    process: JsonLines,
    pending: VecDeque<Notification>,
    sequence: u64,
}

impl Server {
    pub async fn start(command: Command, skills: &Path) -> Result<Self, NativeError> {
        let mut server = Self {
            process: JsonLines::start(PROGRAM, command)?,
            pending: VecDeque::new(),
            sequence: 0,
        };

        server
            .request(
                "initialize",
                json!({
                    "clientInfo": {"name": "tanuki", "title": "Tanuki", "version": "1"},
                    "capabilities": {"experimentalApi": true},
                }),
            )
            .await?;
        server.notify("initialized").await?;
        server
            .request(
                "skills/extraRoots/set",
                json!({"extraRoots": [skills.to_string_lossy()]}),
            )
            .await?;

        Ok(server)
    }

    pub async fn request(&mut self, method: &'static str, params: Value) -> Result<Value, NativeError> {
        self.sequence += 1;
        let id = Some(self.sequence);
        self.process.write(&Outgoing { id, method, params }).await?;

        loop {
            let message = self.read().await?;

            if message.id.as_ref().and_then(Value::as_u64) == id {
                return message.result.ok_or(NativeError::Rejected {
                    program: PROGRAM,
                    method,
                });
            }
            self.pending.extend(notification(message));
        }
    }

    pub async fn next(&mut self) -> Result<Notification, NativeError> {
        if let Some(waiting) = self.pending.pop_front() {
            return Ok(waiting);
        }

        loop {
            if let Some(received) = notification(self.read().await?) {
                return Ok(received);
            }
        }
    }

    pub fn request_when_dropped(&mut self, method: &str, params: Value) -> Result<(), NativeError> {
        let id = Some(self.sequence + 1);
        Ok(self.process.say_when_dropped(&Outgoing { id, method, params })?)
    }

    pub async fn close(self) {
        self.process.close().await;
    }

    async fn notify(&mut self, method: &str) -> Result<(), NativeError> {
        let message = Outgoing {
            id: None,
            method,
            params: Value::Null,
        };
        Ok(self.process.write(&message).await?)
    }

    async fn read(&mut self) -> Result<Incoming, NativeError> {
        loop {
            let message: Incoming = self.process.read().await?;

            match (&message.id, &message.method) {
                (Some(id), Some(_)) => self.deny(id).await?,
                _ => return Ok(message),
            }
        }
    }

    async fn deny(&mut self, id: &Value) -> Result<(), NativeError> {
        let refusal = json!({
            "id": id,
            "error": {"code": METHOD_NOT_FOUND, "message": "Request denied"},
        });
        Ok(self.process.write(&refusal).await?)
    }
}

fn notification(message: Incoming) -> Option<Notification> {
    Some(Notification {
        method: message.method?,
        params: message.params,
    })
}
