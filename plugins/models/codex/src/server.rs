use std::collections::VecDeque;

use serde::Deserialize;
use serde_json::{Value, json};
use tanuki_provider::ModelError;
use tanuki_provider::programs::Lines;
use tokio::process::Command;

pub const NAME: &str = "Codex";
const UNKNOWN_METHOD: i32 = -32601;

#[derive(Debug, Deserialize)]
pub struct Message {
    pub id: Option<Value>,
    pub method: Option<String>,
    #[serde(default)]
    pub params: Value,
    #[serde(default)]
    pub result: Value,
    pub error: Option<Value>,
}

pub struct Server {
    lines: Lines,
    asked: u64,
    early: VecDeque<Message>,
}

impl Server {
    pub async fn start(command: Command, held: impl Send + Sync + 'static) -> Result<Self, ModelError> {
        let mut server = Self { lines: Lines::start(NAME, command, held)?, asked: 0, early: VecDeque::new() };

        let client = json!({ "name": "tanuki", "title": "Tanuki", "version": env!("CARGO_PKG_VERSION") });
        let hello = json!({ "clientInfo": client, "capabilities": { "experimentalApi": true } });
        server.ask("initialize", hello).await?;
        server.lines.write(&json!({ "method": "initialized" })).await?;
        Ok(server)
    }

    pub async fn send(&mut self, method: &str, params: Value) -> Result<u64, ModelError> {
        self.asked += 1;
        self.lines.write(&json!({ "id": self.asked, "method": method, "params": params })).await?;
        Ok(self.asked)
    }

    pub async fn ask(&mut self, method: &str, params: Value) -> Result<Value, ModelError> {
        let asked = self.send(method, params).await?;

        loop {
            let message = self.receive().await?;
            if message.method.is_some() || message.id != Some(asked.into()) {
                self.early.push_back(message);
                continue;
            }

            return match message.error {
                Some(error) => Err(refused(method, &error)),
                None => Ok(message.result),
            };
        }
    }

    pub async fn next(&mut self) -> Result<Message, ModelError> {
        match self.early.pop_front() {
            Some(message) => Ok(message),
            None => self.receive().await,
        }
    }

    pub async fn answer(&mut self, request: &Value, result: Value) -> Result<(), ModelError> {
        self.lines.write(&json!({ "id": request, "result": result })).await
    }

    pub async fn decline(&mut self, request: &Value) -> Result<(), ModelError> {
        let error = json!({ "code": UNKNOWN_METHOD, "message": "Not available here" });
        self.lines.write(&json!({ "id": request, "error": error })).await
    }

    pub async fn is_signed_in(&mut self) -> Result<bool, ModelError> {
        let account = self.ask("account/read", json!({ "refreshToken": false })).await?;
        Ok(!account["account"].is_null())
    }

    async fn receive(&mut self) -> Result<Message, ModelError> {
        loop {
            if let Ok(message) = serde_json::from_value(self.lines.read().await?) {
                return Ok(message);
            }
        }
    }
}

pub fn refused(method: &str, error: &Value) -> ModelError {
    let reason = error["message"].as_str().unwrap_or("no reason given");
    ModelError::Disconnected(format!("it refused {method}: {reason}"))
}
