use std::sync::Arc;
use std::time::Duration;

use bytes::{Bytes, BytesMut};
use serde_json::{Value, json};
use tanuki_protocol::{JobRead, JobStream, LONGEST_WAIT_SECONDS, ToolMessage};
use tokio::sync::Mutex;
use tokio::task::JoinSet;
use tracing::warn;
use uuid::Uuid;

use crate::channel::{Channel, exchange};
use crate::computer::{Computer, ComputerError, line};

const LONGEST_CALL: Duration = Duration::from_secs(24 * 3600);
const LONGEST_MESSAGE: usize = 8 * 1024 * 1024;
const MOST_CALLS: usize = 32;
const INTERNAL_ERROR: i32 = -32603;

struct Answers {
    job: Uuid,
    computer: Arc<Computer>,
    written: Mutex<u64>,
}

pub async fn relay_tools(channel: Channel, computer: Arc<Computer>, job: Uuid) {
    if let Err(error) = follow(channel, computer, job).await {
        warn!(%error, "the agent lost its connection to Core's tools");
    }
}

async fn follow(channel: Channel, computer: Arc<Computer>, job: Uuid) -> Result<(), ComputerError> {
    let answers = Arc::new(Answers { job, computer: computer.clone(), written: Mutex::default() });
    let mut calls = JoinSet::new();
    let mut unread = BytesMut::new();
    let mut from = 0;

    loop {
        let wanted = JobRead { stream: JobStream::Tools, from, limit: None, wait: LONGEST_WAIT_SECONDS };
        let (status, content) = computer.read(job, &wanted).await?;
        from += content.len() as u64;
        unread.extend_from_slice(&content);

        while let Some(end) = unread.iter().position(|byte| *byte == b'\n') {
            let message: ToolMessage = serde_json::from_slice(&unread.split_to(end + 1))?;

            while calls.len() >= MOST_CALLS {
                calls.join_next().await;
            }
            calls.spawn(answer(channel.clone(), answers.clone(), message));
        }
        while calls.try_join_next().is_some() {}

        if unread.len() > LONGEST_MESSAGE || (!status.is_running() && content.is_empty()) {
            return Ok(());
        }
    }
}

async fn answer(channel: Channel, answers: Arc<Answers>, message: ToolMessage) {
    let connection = message.connection;
    let Ok(mut request) = serde_json::from_str::<Value>(&message.message) else {
        return;
    };
    let id = request.get("id").cloned();

    if let Some(id) = &id {
        request["id"] = format!("{connection}:{id}").into();
    }

    let answered = exchange(channel.call_tools().timeout(LONGEST_CALL).json(&request)).await;
    let Some(id) = id else {
        return;
    };

    let reply = answered.ok().flatten().and_then(|reply: Bytes| serde_json::from_slice::<Value>(&reply).ok());
    let mut reply = reply.unwrap_or_else(|| {
        let message = "Tanuki didn't answer; check whether this happened before you try it again";
        json!({"jsonrpc": "2.0", "error": {"code": INTERNAL_ERROR, "message": message}})
    });
    reply["id"] = id;

    if let Err(error) = answers.send(ToolMessage { connection, message: reply.to_string() }).await {
        warn!(%error, "an answer from Core's tools didn't reach the agent");
    }
}

impl Answers {
    async fn send(&self, message: ToolMessage) -> Result<(), ComputerError> {
        let content = line(&message)?;
        let size = content.len() as u64;
        let mut written = self.written.lock().await;

        self.computer.write(self.job, JobStream::Tools, *written, content, false).await?;
        *written += size;
        Ok(())
    }
}
