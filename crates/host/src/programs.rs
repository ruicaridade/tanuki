use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Mutex;
use tokio::task::JoinSet;
use tokio::time::{Instant, interval};
use tracing::{info, warn};

use crate::manifest;
use crate::process::Process;

const IDLE_LIMIT: Duration = Duration::from_secs(60 * 60);
const RETIRE_EVERY: Duration = Duration::from_secs(60);
const SHORTEST_WAIT: Duration = Duration::from_secs(1);
const LONGEST_WAIT: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, thiserror::Error)]
#[error("{0}")]
pub struct Unavailable(pub String);

#[derive(Default)]
enum Slot {
    #[default]
    Stopped,
    Running {
        process: Process,
        used: Instant,
    },
    Failed {
        reason: Unavailable,
        wait: Duration,
        until: Instant,
    },
}

pub struct Programs {
    folders: Vec<PathBuf>,
    slots: Mutex<HashMap<String, Arc<Mutex<Slot>>>>,
}

impl Programs {
    pub fn new(folders: Vec<PathBuf>) -> Self {
        Self { folders, slots: Mutex::default() }
    }

    pub async fn port(&self, name: &str) -> Result<u16, Unavailable> {
        if let Some(slot) = self.slots.lock().await.get(name).cloned() {
            return self.open(name, &slot).await;
        }

        if manifest::find(&self.folders, name).await.is_none() {
            return Err(missing(name));
        }

        let slot = self.slots.lock().await.entry(name.to_owned()).or_default().clone();
        self.open(name, &slot).await
    }

    pub async fn retire(&self) {
        let mut ticks = interval(RETIRE_EVERY);

        loop {
            ticks.tick().await;
            let slots: Vec<_> =
                self.slots.lock().await.iter().map(|(name, slot)| (name.clone(), slot.clone())).collect();

            for (name, slot) in slots {
                let Ok(mut slot) = slot.try_lock() else {
                    continue;
                };
                let idle = matches!(&*slot, Slot::Running { used, .. } if used.elapsed() > IDLE_LIMIT);

                if idle && let Slot::Running { process, .. } = std::mem::take(&mut *slot) {
                    info!(plugin = name, "stopping a plugin that nobody uses");
                    process.stop().await;
                }
            }
        }
    }

    pub async fn stop(&self) {
        let slots: Vec<_> = self.slots.lock().await.drain().map(|(_, slot)| slot).collect();
        let mut stopping = JoinSet::new();

        for slot in slots {
            stopping.spawn(async move {
                if let Slot::Running { process, .. } = std::mem::take(&mut *slot.lock().await) {
                    process.stop().await;
                }
            });
        }

        stopping.join_all().await;
    }

    async fn open(&self, name: &str, slot: &Mutex<Slot>) -> Result<u16, Unavailable> {
        let mut slot = slot.lock().await;
        let mut wait = SHORTEST_WAIT;

        match &mut *slot {
            Slot::Running { process, used } => {
                if process.is_running() {
                    *used = Instant::now();
                    return Ok(process.port);
                }

                warn!(plugin = name, "a plugin ended, so it starts again");
            }
            Slot::Failed { reason, until, .. } if Instant::now() < *until => return Err(reason.clone()),
            Slot::Failed { wait: last, .. } => wait = (*last * 2).min(LONGEST_WAIT),
            Slot::Stopped => {}
        }

        let started = match manifest::find(&self.folders, name).await {
            Some(program) => {
                Process::start(name, &program).await.map_err(|error| Unavailable(error.to_string()))
            }
            None => Err(missing(name)),
        };

        match started {
            Ok(process) => {
                let port = process.port;
                *slot = Slot::Running { process, used: Instant::now() };
                Ok(port)
            }
            Err(reason) => {
                warn!(plugin = name, %reason, "a plugin can't start");
                *slot = Slot::Failed { reason: reason.clone(), wait, until: Instant::now() + wait };
                Err(reason)
            }
        }
    }
}

fn missing(name: &str) -> Unavailable {
    Unavailable(format!("the plugin host has no plugin named {name:?}"))
}
