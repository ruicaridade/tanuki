use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::io::{AsyncWriteExt, stdout};
use tokio::sync::{mpsc, oneshot};
use tracing::warn;

use crate::errors::{AdapterError, Result};
use crate::protocol::{Dialect, Failure, Incoming, Outgoing, SessionUpdate, Update, Version, Withdrawal};

type Answer = Result<Value, Failure>;

#[derive(Default)]
struct Questions {
    asked: u64,
    waiting: HashMap<u64, oneshot::Sender<Answer>>,
}

pub struct Editor {
    lines: mpsc::UnboundedSender<String>,
    questions: Mutex<Questions>,
    dialect: Mutex<Dialect>,
}

struct OpenQuestion<'a> {
    editor: &'a Editor,
    id: u64,
}

impl Drop for OpenQuestion<'_> {
    fn drop(&mut self) {
        if self.editor.lock().waiting.remove(&self.id).is_some() {
            let _ = self.editor.notify("$/cancel_request", Withdrawal { request_id: self.id });
        }
    }
}

impl Editor {
    pub fn new() -> Self {
        let (lines, written) = mpsc::unbounded_channel();
        tokio::spawn(write_lines(written));
        Self { lines, questions: Mutex::default(), dialect: Mutex::new(Dialect::First) }
    }

    pub fn speak(&self, dialect: Dialect) {
        *self.dialect.lock().unwrap_or_else(PoisonError::into_inner) = dialect;
    }

    pub fn dialect(&self) -> Dialect {
        *self.dialect.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn update(&self, session_id: &str, update: Update) -> Result<()> {
        self.notify("session/update", SessionUpdate { session_id, update })
    }

    pub fn answer(&self, id: Value, answer: Result<Value>) {
        let sent = match answer {
            Ok(result) => self.send(&Outgoing::Answer { jsonrpc: Version::JsonRpc, id, result }),
            Err(error) => {
                let error = error.failure();
                self.send(&Outgoing::<()>::Refusal { jsonrpc: Version::JsonRpc, id, error })
            }
        };

        if let Err(error) = sent {
            warn!(%error, "couldn't answer the editor");
        }
    }

    pub async fn ask<T: DeserializeOwned>(&self, method: &'static str, params: impl Serialize) -> Result<T> {
        let (sender, answer) = oneshot::channel();
        let id = {
            let mut questions = self.lock();
            questions.asked += 1;
            let id = questions.asked;
            questions.waiting.insert(id, sender);
            id
        };
        let _open = OpenQuestion { editor: self, id };

        self.send(&Outgoing::Request { jsonrpc: Version::JsonRpc, id, method, params })?;
        let answer = answer.await.map_err(|_| AdapterError::EditorGone)?;
        let answer = answer.map_err(|failure| AdapterError::EditorRefused(failure.message))?;
        serde_json::from_value(answer).map_err(AdapterError::Malformed)
    }

    pub fn settle(&self, incoming: Incoming) {
        let id = incoming.id.as_ref().and_then(Value::as_u64);
        let Some(asker) = id.and_then(|id| self.lock().waiting.remove(&id)) else {
            return;
        };

        let answer = match incoming.error {
            Some(failure) => Err(failure),
            None => Ok(incoming.result.unwrap_or_default()),
        };
        let _ = asker.send(answer);
    }

    fn notify(&self, method: &'static str, params: impl Serialize) -> Result<()> {
        self.send(&Outgoing::Notification { jsonrpc: Version::JsonRpc, method, params })
    }

    fn send<T: Serialize>(&self, message: &Outgoing<T>) -> Result<()> {
        let line = serde_json::to_string(message).map_err(AdapterError::Malformed)?;
        self.lines.send(line).map_err(|_| AdapterError::EditorGone)
    }

    fn lock(&self) -> MutexGuard<'_, Questions> {
        self.questions.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

async fn write_lines(mut lines: mpsc::UnboundedReceiver<String>) {
    let mut output = stdout();

    while let Some(mut line) = lines.recv().await {
        line.push('\n');

        if output.write_all(line.as_bytes()).await.is_err() || output.flush().await.is_err() {
            return;
        }
    }
}
