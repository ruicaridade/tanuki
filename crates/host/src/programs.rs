use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tanuki_protocol::ProgramState;
use tokio::sync::Mutex;
use tokio::task::JoinSet;
use tokio::time::{Instant, interval};
use tracing::{info, warn};

use crate::manifest;
use crate::process::{Environment, Process};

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
        process: Box<Process>,
        environment: Environment,
        used: Instant,
    },
    Failed {
        reason: Unavailable,
        environment: Environment,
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

    pub async fn port(&self, name: &str, environment: Environment) -> Result<u16, Unavailable> {
        let known = self.slots.lock().await.get(name).cloned();

        if let Some(slot) = known {
            return self.open(name, &slot, environment).await;
        }

        if manifest::find(&self.folders, name).await.is_none() {
            return Err(missing(name));
        }

        let slot = self.slots.lock().await.entry(name.to_owned()).or_default().clone();
        self.open(name, &slot, environment).await
    }

    pub async fn state(&self, name: &str, wanted: &Environment) -> Option<ProgramState> {
        let Some(slot) = self.slots.lock().await.get(name).cloned() else {
            return manifest::find(&self.folders, name).await.map(|_| ProgramState::Stopped);
        };
        let Ok(mut slot) = slot.try_lock() else {
            return Some(ProgramState::Starting);
        };

        if let Slot::Running { process, .. } = &mut *slot
            && process.is_running()
        {
            return Some(ProgramState::Running);
        }

        Some(match &*slot {
            Slot::Stopped => ProgramState::Stopped,
            Slot::Running { environment, .. } | Slot::Failed { environment, .. } if environment == wanted => {
                ProgramState::Failed
            }
            Slot::Running { .. } | Slot::Failed { .. } => ProgramState::Stopped,
        })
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

    async fn open(
        &self,
        name: &str,
        slot: &Mutex<Slot>,
        environment: Environment,
    ) -> Result<u16, Unavailable> {
        let mut slot = slot.lock().await;
        let mut wait = SHORTEST_WAIT;

        if let Slot::Running { process, environment: given, used } = &mut *slot {
            let is_running = process.is_running();

            if is_running && *given == environment {
                *used = Instant::now();
                return Ok(process.port);
            }

            if is_running {
                info!(plugin = name, "the settings of a plugin changed, so it starts again");
            } else {
                warn!(plugin = name, "a plugin ended, so it starts again");
            }

            if let Slot::Running { process, .. } = std::mem::take(&mut *slot) {
                process.stop().await;
            }
        }

        match &*slot {
            Slot::Failed { reason, environment: given, wait: last, until } if *given == environment => {
                if Instant::now() < *until {
                    return Err(reason.clone());
                }

                wait = (*last * 2).min(LONGEST_WAIT);
            }
            Slot::Failed { .. } | Slot::Running { .. } | Slot::Stopped => {}
        }

        let started = match manifest::find(&self.folders, name).await {
            Some(program) => Process::start(name, &program, &environment)
                .await
                .map_err(|error| Unavailable(error.to_string())),
            None => Err(missing(name)),
        };

        match started {
            Ok(process) => {
                let port = process.port;
                *slot = Slot::Running { process: Box::new(process), environment, used: Instant::now() };
                Ok(port)
            }
            Err(reason) => {
                warn!(plugin = name, %reason, "a plugin can't start");
                let until = Instant::now() + wait;
                *slot = Slot::Failed { reason: reason.clone(), environment, wait, until };
                Err(reason)
            }
        }
    }
}

fn missing(name: &str) -> Unavailable {
    Unavailable(format!("the plugin host has no plugin named {name:?}"))
}

#[cfg(test)]
mod tests {
    use std::env::{current_exe, var, var_os};
    use std::fs;
    use std::net::TcpListener;
    use std::thread::park;

    use serde_json::json;
    use tempfile::{TempDir, tempdir};
    use tokio::time::{sleep, timeout};

    use super::*;

    const PATIENCE: Duration = Duration::from_secs(10);
    const NEVER_LISTENS: &str = "NEVER_LISTENS";
    const LISTENER: [&str; 4] =
        ["programs::tests::the_listener_of_the_other_tests", "--exact", "--ignored", "--nocapture"];

    fn offer(folder: &TempDir, name: &str, run: &[&str]) {
        let plugin = folder.path().join(name);
        fs::create_dir(&plugin).unwrap();
        let manifest = json!({ "name": name, "run": run });
        fs::write(plugin.join("plugin.json"), manifest.to_string()).unwrap();
    }

    fn offer_listener(folder: &TempDir, name: &str) {
        let program = current_exe().unwrap();
        offer(folder, name, &[&[program.to_str().unwrap()], &LISTENER[..]].concat());
    }

    fn environment(variable: &str) -> Environment {
        Environment::from([(variable.to_owned(), "yes".to_owned())])
    }

    #[test]
    #[ignore = "other tests run it as a plugin"]
    fn the_listener_of_the_other_tests() {
        let Some(port) = var("PORT").ok().and_then(|port| port.parse::<u16>().ok()) else {
            return;
        };
        let _listener =
            var_os(NEVER_LISTENS).is_none().then(|| TcpListener::bind(("127.0.0.1", port)).unwrap());

        loop {
            park();
        }
    }

    #[tokio::test]
    async fn a_restart_that_hangs_leaves_other_plugins_alone() {
        let folder = tempdir().unwrap();
        offer_listener(&folder, "stuck");
        offer_listener(&folder, "other");
        let programs = Arc::new(Programs::new(vec![folder.path().to_owned()]));
        programs.port("stuck", Environment::new()).await.unwrap();

        let restarting = programs.clone();
        let restart = tokio::spawn(async move { restarting.port("stuck", environment(NEVER_LISTENS)).await });

        let answers = timeout(PATIENCE, async {
            while programs.state("stuck", &Environment::new()).await != Some(ProgramState::Starting) {
                sleep(Duration::from_millis(10)).await;
            }

            assert_eq!(programs.state("other", &Environment::new()).await, Some(ProgramState::Stopped));
            programs.port("other", Environment::new()).await.unwrap();
            assert_eq!(programs.state("other", &Environment::new()).await, Some(ProgramState::Running));
        });
        answers.await.unwrap();
        assert!(!restart.is_finished());

        restart.abort();
        let _ = restart.await;
        programs.stop().await;
    }

    #[tokio::test]
    async fn asking_for_the_state_starts_nothing() {
        let folder = tempdir().unwrap();
        offer(&folder, "broken", &["false"]);
        let programs = Programs::new(vec![folder.path().to_owned()]);

        assert_eq!(programs.state("broken", &Environment::new()).await, Some(ProgramState::Stopped));
        assert!(programs.slots.lock().await.is_empty());
        assert_eq!(programs.state("unknown", &Environment::new()).await, None);

        assert!(programs.port("broken", Environment::new()).await.is_err());
        assert_eq!(programs.state("broken", &Environment::new()).await, Some(ProgramState::Failed));
    }

    #[tokio::test]
    async fn corrected_settings_forget_a_failure() {
        let folder = tempdir().unwrap();
        let program = current_exe().unwrap();
        let guarded = ["sh", "-c", r#"[ -n "$CORRECTED" ] && exec "$0" "$@""#, program.to_str().unwrap()];
        offer(&folder, "picky", &[&guarded, &LISTENER[..]].concat());
        let programs = Programs::new(vec![folder.path().to_owned()]);

        assert!(programs.port("picky", Environment::new()).await.is_err());
        assert_eq!(programs.state("picky", &Environment::new()).await, Some(ProgramState::Failed));

        let corrected = environment("CORRECTED");
        assert_eq!(programs.state("picky", &corrected).await, Some(ProgramState::Stopped));
        programs.port("picky", corrected.clone()).await.unwrap();
        assert_eq!(programs.state("picky", &corrected).await, Some(ProgramState::Running));
        programs.stop().await;
    }
}
