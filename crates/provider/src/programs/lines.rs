use std::env;
use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex, PoisonError};

use futures::{SinkExt, StreamExt};
use serde_json::Value;
use tokio::io::{AsyncReadExt, BufReader};
use tokio::process::{ChildStderr, ChildStdin, ChildStdout, Command};
use tokio_util::codec::{FramedRead, FramedWrite, LinesCodec, LinesCodecError};
use tracing::debug;

use super::running::Running;
use crate::ModelError;

const LONGEST_LINE: usize = 64 * 1024 * 1024;
const KEPT_ERRORS: usize = 4_000;
const INHERITED: [&str; 17] = [
    "PATH",
    "HOME",
    "USER",
    "LANG",
    "LC_ALL",
    "TZ",
    "TMPDIR",
    "SSL_CERT_FILE",
    "SSL_CERT_DIR",
    "NODE_EXTRA_CA_CERTS",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "no_proxy",
    "ALL_PROXY",
];

pub fn isolated(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.env_clear();

    for name in INHERITED {
        if let Some(value) = env::var_os(name) {
            command.env(name, value);
        }
    }

    command
}

pub struct Lines {
    name: &'static str,
    input: FramedWrite<ChildStdin, LinesCodec>,
    output: FramedRead<ChildStdout, LinesCodec>,
    errors: Arc<Mutex<Vec<u8>>>,
    _running: Running,
}

impl Lines {
    pub fn start(
        name: &'static str,
        mut command: Command,
        held: impl Send + Sync + 'static,
    ) -> Result<Self, ModelError> {
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());

        let mut running = Running::start(command, held)
            .map_err(|error| ModelError::Disconnected(format!("{name} couldn't start: {error}")))?;
        let child = running.child();
        let closed = || ModelError::Disconnected(format!("{name} started without its streams"));
        let input = child.stdin.take().ok_or_else(closed)?;
        let output = child.stdout.take().ok_or_else(closed)?;
        let errors = Arc::new(Mutex::new(Vec::new()));
        tokio::spawn(keep(child.stderr.take().ok_or_else(closed)?, errors.clone()));

        Ok(Self {
            name,
            input: FramedWrite::new(input, LinesCodec::new()),
            output: FramedRead::new(output, LinesCodec::new_with_max_length(LONGEST_LINE)),
            errors,
            _running: running,
        })
    }

    pub async fn write(&mut self, message: &Value) -> Result<(), ModelError> {
        let written = self.input.send(message.to_string()).await;
        written.map_err(|error| self.disconnected(&error.to_string()))
    }

    pub async fn read(&mut self) -> Result<Value, ModelError> {
        loop {
            let line = match self.output.next().await {
                Some(Ok(line)) => line,
                Some(Err(LinesCodecError::MaxLineLengthExceeded)) => {
                    return Err(self.disconnected("it wrote a line that is too long"));
                }
                Some(Err(LinesCodecError::Io(error))) => return Err(self.disconnected(&error.to_string())),
                None => return Err(self.disconnected("it stopped")),
            };

            match serde_json::from_str(&line) {
                Ok(message) => return Ok(message),
                Err(_) => debug!(program = self.name, "the program wrote something that isn't a message"),
            }
        }
    }

    fn disconnected(&self, reason: &str) -> ModelError {
        let errors = self.errors.lock().unwrap_or_else(PoisonError::into_inner);
        let errors = String::from_utf8_lossy(&errors).trim().to_owned();

        ModelError::Disconnected(format!("{}: {reason}. {errors}", self.name).trim_end().to_owned())
    }
}

async fn keep(errors: ChildStderr, kept: Arc<Mutex<Vec<u8>>>) {
    let mut errors = BufReader::new(errors);
    let mut read = [0; 1024];

    while let Ok(size @ 1..) = errors.read(&mut read).await {
        let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
        kept.extend_from_slice(&read[..size]);
        let excess = kept.len().saturating_sub(KEPT_ERRORS);
        kept.drain(..excess);
    }
}
