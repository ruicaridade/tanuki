use std::net::SocketAddr;
use std::process::Stdio;
use std::time::Duration;

use futures::future::join_all;
use tokio::net::TcpStream;
use tokio::process::Command;
use tokio::sync::watch;
use tokio::time::{sleep, timeout};
use tracing::{info, warn};

use crate::error::{ComputerError, Result};

const ANSWER_LIMIT: Duration = Duration::from_secs(2);
const CHECK_LIMIT: Duration = Duration::from_secs(20);
const CHECK_PATH: &str = "/usr/local/bin:/usr/bin:/bin";
const PAUSE: Duration = Duration::from_millis(500);

pub struct Guard(watch::Sender<Option<Vec<String>>>);

impl Guard {
    pub fn open(allowed: bool) -> Self {
        Self(watch::Sender::new(allowed.then(Vec::new)))
    }

    pub async fn watch(&self, blocked: &[SocketAddr], check: Option<&str>) {
        loop {
            let mut reachable = reachable(blocked).await;
            if let Some(check) = check {
                reachable.extend(refusal(check).await);
            }
            let passed = reachable.is_empty();

            if passed {
                info!("every address that has to be closed is closed");
            } else {
                warn!(?reachable, "addresses that have to be closed are still open");
            }

            self.0.send_replace(Some(reachable));
            if passed {
                return;
            }
            sleep(PAUSE).await;
        }
    }

    pub fn reachable(&self) -> Vec<String> {
        self.0.borrow().clone().unwrap_or_default()
    }

    pub fn check(&self) -> Result<()> {
        match self.0.borrow().as_deref() {
            None => Err(ComputerError::Checking),
            Some([]) => Ok(()),
            Some(reachable) => Err(ComputerError::Unguarded(reachable.join(", "))),
        }
    }
}

async fn reachable(addresses: &[SocketAddr]) -> Vec<String> {
    let attempts = addresses.iter().map(async |address| {
        let answered = timeout(ANSWER_LIMIT, TcpStream::connect(address)).await;
        matches!(answered, Ok(Ok(_))).then(|| address.to_string())
    });

    join_all(attempts).await.into_iter().flatten().collect()
}

async fn refusal(check: &str) -> Option<String> {
    let running = Command::new("/bin/bash")
        .args(["-c", check])
        .env_clear()
        .env("PATH", CHECK_PATH)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();

    let found = match timeout(CHECK_LIMIT, running).await {
        Ok(Ok(output)) if output.status.success() => return None,
        Ok(Ok(output)) => String::from_utf8_lossy(&output.stdout).trim().to_owned(),
        Ok(Err(error)) => format!("something, because its check couldn't run ({error})"),
        Err(_) => "something, because its check took too long".to_owned(),
    };

    Some(if found.is_empty() { "something, because its check failed".to_owned() } else { found })
}
