use std::collections::BTreeMap;
use std::env::var_os;
use std::io;
use std::net::Ipv4Addr;
use std::process::Stdio;
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process_group};
use tokio::net::{TcpListener, TcpStream};
use tokio::process::{Child, Command};
use tokio::time::{Instant, sleep, timeout};
use tracing::{info, warn};

use crate::manifest::Program;

const START_LIMIT: Duration = Duration::from_secs(60);
const STOP_LIMIT: Duration = Duration::from_secs(10);
const PAUSE: Duration = Duration::from_millis(50);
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
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "NO_PROXY",
    "http_proxy",
    "https_proxy",
    "no_proxy",
    "RUST_LOG",
    "RUST_BACKTRACE",
];

pub type Environment = BTreeMap<String, String>;

#[derive(Debug, thiserror::Error)]
pub enum StartError {
    #[error("its program {command:?} can't run: {reason}")]
    Program { command: String, reason: io::Error },
    #[error("its program ended while it started ({0})")]
    Ended(std::process::ExitStatus),
    #[error("its program didn't listen on PORT in time")]
    Slow,
    #[error(transparent)]
    Io(#[from] io::Error),
}

pub struct Process {
    pub port: u16,
    name: String,
    child: Child,
}

impl Process {
    pub async fn start(name: &str, program: &Program, environment: &Environment) -> Result<Self, StartError> {
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?.local_addr()?.port();
        let child = Command::new(&program.command)
            .args(&program.arguments)
            .current_dir(&program.folder)
            .env_clear()
            .envs(INHERITED.iter().filter_map(|name| Some((name, var_os(name)?))))
            .envs(environment)
            .env("PORT", port.to_string())
            .stdin(Stdio::null())
            .process_group(0)
            .kill_on_drop(true)
            .spawn()
            .map_err(|reason| StartError::Program { command: program.command.clone(), reason })?;

        let mut process = Self { port, name: name.to_owned(), child };

        match process.listening().await {
            Ok(()) => {
                info!(plugin = name, port, "started a plugin");
                Ok(process)
            }
            Err(error) => {
                process.stop().await;
                Err(error)
            }
        }
    }

    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub async fn stop(mut self) {
        let group = self.child.id().and_then(|id| Pid::from_raw(id.cast_signed()));
        let Some(group) = group else {
            return;
        };

        let _ = kill_process_group(group, Signal::TERM);

        if timeout(STOP_LIMIT, self.child.wait()).await.is_err() {
            warn!(plugin = self.name, "a plugin didn't stop by itself");
        }

        let _ = kill_process_group(group, Signal::KILL);
        let _ = self.child.wait().await;
    }

    async fn listening(&mut self) -> Result<(), StartError> {
        let deadline = Instant::now() + START_LIMIT;

        while Instant::now() < deadline {
            if let Some(status) = self.child.try_wait()? {
                return Err(StartError::Ended(status));
            }

            if TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).await.is_ok() {
                return Ok(());
            }

            sleep(PAUSE).await;
        }

        Err(StartError::Slow)
    }
}
