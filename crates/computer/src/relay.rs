use std::collections::HashMap;
use std::env;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use serde_json::json;
use tanuki_protocol::{COMPUTER_TOOLS, TOOLS_SOCKET_VARIABLE, ToolMessage};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::{Mutex, mpsc};
use tracing::warn;

use crate::jobs::{Buffer, Job, Jobs};

const WAITING_ANSWERS: usize = 64;
const LONGEST_MESSAGE: u64 = 4 * 1024 * 1024;

#[derive(Default)]
pub struct ToolLine {
    pub calls: Buffer,
    next: AtomicU32,
    connections: Mutex<HashMap<u32, mpsc::Sender<String>>>,
}

impl ToolLine {
    pub async fn answer(&self, message: ToolMessage) {
        let connection = self.connections.lock().await.get(&message.connection).cloned();

        if let Some(connection) = connection {
            connection.send(message.message).await.ok();
        }
    }

    async fn follow(&self, stream: UnixStream) -> io::Result<()> {
        let connection = self.next.fetch_add(1, Ordering::Relaxed);
        let (answers, mut waiting) = mpsc::channel::<String>(WAITING_ANSWERS);
        self.connections.lock().await.insert(connection, answers);

        let (reader, mut writer) = stream.into_split();
        let mut reader = BufReader::new(reader);
        let calls = async {
            loop {
                let mut line = String::new();
                let read =
                    tokio::io::AsyncReadExt::take(&mut reader, LONGEST_MESSAGE).read_line(&mut line).await?;
                if read == 0 || !line.ends_with('\n') {
                    return Ok(());
                }

                let message = ToolMessage { connection, message: line.trim_end().to_owned() };
                self.calls.append(format!("{}\n", json!(message)).as_bytes()).await;
            }
        };
        let answers = async {
            while let Some(answer) = waiting.recv().await {
                writer.write_all(format!("{answer}\n").as_bytes()).await?;
            }
            Ok(())
        };

        let ended = tokio::select! { ended = calls => ended, ended = answers => ended };
        self.connections.lock().await.remove(&connection);
        ended
    }
}

pub async fn listen(place: PathBuf, jobs: Arc<Jobs>) -> io::Result<()> {
    tokio::fs::remove_file(&place).await.ok();
    let listener = UnixListener::bind(&place)?;

    loop {
        let (stream, _) = listener.accept().await?;
        let Some(job) = caller(&stream, &jobs) else {
            warn!("a program that belongs to no agent asked for its tools");
            continue;
        };

        tokio::spawn(async move { job.tools.follow(stream).await });
    }
}

fn caller(stream: &UnixStream, jobs: &Jobs) -> Option<Arc<Job>> {
    let process = stream.peer_cred().ok()?.pid()?;
    jobs.agent_of(u32::try_from(process).ok()?)
}

pub async fn run() -> io::Result<()> {
    let place = env::var_os(TOOLS_SOCKET_VARIABLE).unwrap_or_else(|| COMPUTER_TOOLS.into());
    let (mut answers, mut calls) = UnixStream::connect(Path::new(&place)).await?.into_split();

    tokio::select! {
        ended = async { tokio::io::copy(&mut tokio::io::stdin(), &mut calls).await } => ended?,
        ended = async {
            let mut output = tokio::io::stdout();
            let mut answers = BufReader::new(&mut answers);
            let mut line = Vec::new();
            loop {
                line.clear();
                if answers.read_until(b'\n', &mut line).await? == 0 {
                    return io::Result::Ok(0);
                }
                output.write_all(&line).await?;
                output.flush().await?;
            }
        } => ended?,
    };

    Ok(())
}
