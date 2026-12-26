use std::net::SocketAddr;
use std::time::Duration;

use futures::future::join_all;
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio::time::{sleep, timeout};
use tracing::{info, warn};

use crate::error::{ComputerError, Result};

const ANSWER_LIMIT: Duration = Duration::from_secs(2);
const PAUSE: Duration = Duration::from_millis(500);

pub struct Guard(watch::Sender<Option<Vec<String>>>);

impl Guard {
    pub fn open(allowed: bool) -> Self {
        Self(watch::Sender::new(allowed.then(Vec::new)))
    }

    pub async fn watch(&self, blocked: &[SocketAddr]) {
        loop {
            let reachable = reachable(blocked).await;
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
