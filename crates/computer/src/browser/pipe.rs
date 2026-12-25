use std::collections::HashMap;
use std::io;
use std::os::fd::OwnedFd;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::unix::pipe;
use tokio::sync::{mpsc, oneshot};
use tokio::time::timeout;

use crate::browser::BrowserError;

const ANSWER_LIMIT: Duration = Duration::from_secs(20);
const LARGEST_MESSAGE: u64 = 32 * 1024 * 1024;
const QUEUED_CALLS: usize = 64;

type Waiting = Arc<Mutex<HashMap<u64, oneshot::Sender<Result<Value, BrowserError>>>>>;

#[derive(Clone)]
pub struct Pipe {
    calls: mpsc::Sender<Vec<u8>>,
    waiting: Waiting,
    last: Arc<AtomicU64>,
}

#[derive(Debug)]
pub struct Notification {
    pub method: String,
    pub parameters: Value,
    pub session: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Message {
    id: Option<u64>,
    method: Option<String>,
    #[serde(default)]
    params: Value,
    #[serde(default)]
    result: Value,
    error: Option<Refusal>,
    session_id: Option<String>,
}

#[derive(Deserialize)]
struct Refusal {
    message: String,
}

impl Pipe {
    pub fn open(
        calls: OwnedFd,
        answers: OwnedFd,
    ) -> io::Result<(Self, mpsc::UnboundedReceiver<Notification>)> {
        let mut writer = pipe::Sender::from_owned_fd(calls)?;
        let reader = BufReader::new(pipe::Receiver::from_owned_fd(answers)?);
        let (sender, mut queued) = mpsc::channel::<Vec<u8>>(QUEUED_CALLS);
        let (notify, notifications) = mpsc::unbounded_channel();
        let waiting = Waiting::default();

        tokio::spawn(async move {
            while let Some(message) = queued.recv().await {
                if writer.write_all(&message).await.is_err() {
                    break;
                }
            }
        });
        tokio::spawn(listen(reader, waiting.clone(), notify));

        Ok((Self { calls: sender, waiting, last: Arc::default() }, notifications))
    }

    pub async fn call(
        &self,
        session: Option<&str>,
        method: &str,
        parameters: Value,
    ) -> Result<Value, BrowserError> {
        let (id, message) = self.compose(session, method, parameters);
        let (answer, answered) = oneshot::channel();
        lock(&self.waiting).insert(id, answer);

        if self.calls.send(message).await.is_err() {
            lock(&self.waiting).remove(&id);
            return Err(BrowserError::Closed);
        }

        let answered = timeout(ANSWER_LIMIT, answered).await;
        lock(&self.waiting).remove(&id);
        answered.map_err(|_| BrowserError::Silent)?.map_err(|_| BrowserError::Closed)?
    }

    pub async fn tell(
        &self,
        session: Option<&str>,
        method: &str,
        parameters: Value,
    ) -> Result<(), BrowserError> {
        let (_, message) = self.compose(session, method, parameters);
        self.calls.send(message).await.map_err(|_| BrowserError::Closed)
    }

    fn compose(&self, session: Option<&str>, method: &str, parameters: Value) -> (u64, Vec<u8>) {
        let id = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        let mut message = json!({ "id": id, "method": method, "params": parameters });
        if let Some(session) = session {
            message["sessionId"] = session.into();
        }

        let mut message = message.to_string().into_bytes();
        message.push(0);
        (id, message)
    }
}

async fn listen(
    mut reader: BufReader<pipe::Receiver>,
    waiting: Waiting,
    notify: mpsc::UnboundedSender<Notification>,
) {
    let mut content = Vec::new();

    loop {
        content.clear();
        let read = (&mut reader).take(LARGEST_MESSAGE).read_until(0, &mut content).await;
        if !matches!(read, Ok(size) if size > 0) || content.pop() != Some(0) {
            break;
        }

        let Ok(message) = serde_json::from_slice::<Message>(&content) else { continue };
        let Some(id) = message.id else {
            let Some(method) = message.method else { continue };
            let notification =
                Notification { method, parameters: message.params, session: message.session_id };
            if notify.send(notification).is_err() {
                break;
            }
            continue;
        };

        if let Some(answer) = lock(&waiting).remove(&id) {
            let result =
                message.error.map_or(Ok(message.result), |error| Err(BrowserError::Refused(error.message)));
            answer.send(result).ok();
        }
    }

    lock(&waiting).clear();
}

fn lock<T>(shared: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}
