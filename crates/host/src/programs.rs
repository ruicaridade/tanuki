use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex as SyncMutex, PoisonError};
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
        usage: Arc<Usage>,
    },
    Failed {
        reason: Unavailable,
        environment: Environment,
        wait: Duration,
        until: Instant,
    },
}

struct Usage(SyncMutex<Instant>);

impl Usage {
    fn new() -> Arc<Self> {
        Arc::new(Self(SyncMutex::new(Instant::now())))
    }

    fn end(&self) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = Instant::now();
    }

    fn is_idle(self: &Arc<Self>) -> bool {
        let ended = *self.0.lock().unwrap_or_else(PoisonError::into_inner);
        Arc::strong_count(self) == 1 && ended.elapsed() > IDLE_LIMIT
    }
}

pub struct OpenRequest {
    pub port: u16,
    usage: Arc<Usage>,
}

impl Drop for OpenRequest {
    fn drop(&mut self) {
        self.usage.end();
    }
}

pub struct Programs {
    folders: Vec<PathBuf>,
    slots: Mutex<HashMap<String, Arc<Mutex<Slot>>>>,
}

impl Programs {
    pub fn new(folders: Vec<PathBuf>) -> Self {
        Self { folders, slots: Mutex::default() }
    }

    pub async fn request(&self, name: &str, environment: Environment) -> Result<OpenRequest, Unavailable> {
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
            self.stop_idle().await;
        }
    }

    async fn stop_idle(&self) {
        let slots: Vec<_> =
            self.slots.lock().await.iter().map(|(name, slot)| (name.clone(), slot.clone())).collect();

        for (name, slot) in slots {
            let Ok(mut slot) = slot.try_lock() else {
                continue;
            };
            let idle = matches!(&*slot, Slot::Running { usage, .. } if usage.is_idle());

            if idle && let Slot::Running { process, .. } = std::mem::take(&mut *slot) {
                info!(plugin = name, "stopping a plugin that nobody uses");
                process.stop().await;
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
    ) -> Result<OpenRequest, Unavailable> {
        let mut slot = slot.lock().await;
        let mut wait = SHORTEST_WAIT;

        if let Slot::Running { process, environment: given, usage } = &mut *slot {
            let is_running = process.is_running();

            if is_running && *given == environment {
                return Ok(OpenRequest { port: process.port, usage: usage.clone() });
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
                let (port, usage) = (process.port, Usage::new());
                *slot = Slot::Running { process: Box::new(process), environment, usage: usage.clone() };
                Ok(OpenRequest { port, usage })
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
    use std::io::{Read, Write};
    use std::net::{Ipv4Addr, TcpListener as BlockingListener};
    use std::thread::{self, park};

    use reqwest::{Client, Response};
    use serde_json::json;
    use tempfile::{TempDir, tempdir};
    use tokio::net::TcpListener;
    use tokio::time::{advance, pause, resume, sleep, timeout};

    use super::*;
    use crate::routes::router;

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
        let _listener = var_os(NEVER_LISTENS)
            .is_none()
            .then(|| BlockingListener::bind((Ipv4Addr::LOCALHOST, port)).unwrap());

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
        programs.request("stuck", Environment::new()).await.unwrap();

        let restarting = programs.clone();
        let restart =
            tokio::spawn(async move { restarting.request("stuck", environment(NEVER_LISTENS)).await });

        let answers = timeout(PATIENCE, async {
            while programs.state("stuck", &Environment::new()).await != Some(ProgramState::Starting) {
                sleep(Duration::from_millis(10)).await;
            }

            assert_eq!(programs.state("other", &Environment::new()).await, Some(ProgramState::Stopped));
            programs.request("other", Environment::new()).await.unwrap();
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

        assert!(programs.request("broken", Environment::new()).await.is_err());
        assert_eq!(programs.state("broken", &Environment::new()).await, Some(ProgramState::Failed));
    }

    #[tokio::test]
    async fn corrected_settings_forget_a_failure() {
        let folder = tempdir().unwrap();
        let program = current_exe().unwrap();
        let guarded = ["sh", "-c", r#"[ -n "$CORRECTED" ] && exec "$0" "$@""#, program.to_str().unwrap()];
        offer(&folder, "picky", &[&guarded, &LISTENER[..]].concat());
        let programs = Programs::new(vec![folder.path().to_owned()]);

        assert!(programs.request("picky", Environment::new()).await.is_err());
        assert_eq!(programs.state("picky", &Environment::new()).await, Some(ProgramState::Failed));

        let corrected = environment("CORRECTED");
        assert_eq!(programs.state("picky", &corrected).await, Some(ProgramState::Stopped));
        programs.request("picky", corrected.clone()).await.unwrap();
        assert_eq!(programs.state("picky", &corrected).await, Some(ProgramState::Running));
        programs.stop().await;
    }

    const PROGRAM: &str = "programs::tests::begins_answers_that_never_end";
    const TOKEN: &str = "a token for the tests of the plugin host";
    const ANSWER: &[u8] = b"HTTP/1.1 200 OK\r\ntransfer-encoding: chunked\r\n\r\n5\r\nalive\r\n";

    #[test]
    #[ignore = "it is the program that the other tests start"]
    fn begins_answers_that_never_end() {
        let port: u16 = var("PORT").unwrap().parse().unwrap();

        for stream in BlockingListener::bind((Ipv4Addr::LOCALHOST, port)).unwrap().incoming() {
            thread::spawn(move || {
                let mut stream = stream.unwrap();

                if stream.read(&mut [0; 4096]).is_ok_and(|size| size > 0) {
                    stream.write_all(ANSWER).unwrap();
                    let _ = stream.read_to_end(&mut Vec::new());
                }
            });
        }
    }

    struct Hosting {
        programs: Arc<Programs>,
        address: String,
        _folder: TempDir,
    }

    impl Hosting {
        async fn start() -> Self {
            let folder = TempDir::new().unwrap();
            let program = current_exe().unwrap();
            offer(&folder, "ears", &[program.to_str().unwrap(), "--exact", PROGRAM, "--ignored"]);

            let programs = Arc::new(Programs::new(vec![folder.path().to_owned()]));
            let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
            let address = format!("http://{}/ears/listen", listener.local_addr().unwrap());
            let router = router(programs.clone(), TOKEN.to_owned().into()).unwrap();
            tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
            Self { programs, address, _folder: folder }
        }

        async fn ask(&self) -> Response {
            let client = Client::builder().no_proxy().build().unwrap();
            let mut response = client.post(&self.address).bearer_auth(TOKEN).send().await.unwrap();
            assert_eq!(response.chunk().await.unwrap().unwrap(), "alive");
            response
        }

        async fn slot(&self) -> Arc<Mutex<Slot>> {
            self.programs.slots.lock().await["ears"].clone()
        }

        async fn is_running_after(&self, idle: Duration) -> bool {
            pause();
            advance(idle).await;
            resume();
            self.programs.stop_idle().await;
            matches!(&*self.slot().await.lock().await, Slot::Running { .. })
        }

        async fn until_answered(&self) {
            let slot = self.slot().await;
            let is_open = async || matches!(&*slot.lock().await, Slot::Running { usage, .. } if Arc::strong_count(usage) > 1);
            let answered = async {
                while is_open().await {
                    sleep(Duration::from_millis(10)).await;
                }
            };
            timeout(Duration::from_secs(10), answered).await.unwrap();
        }
    }

    #[tokio::test]
    async fn a_program_retires_only_an_hour_after_its_last_open_request() {
        let hosting = Hosting::start().await;
        let response = hosting.ask().await;
        assert!(hosting.is_running_after(IDLE_LIMIT * 3).await);

        drop(response);
        hosting.until_answered().await;
        assert!(hosting.is_running_after(IDLE_LIMIT / 2).await);
        assert!(!hosting.is_running_after(IDLE_LIMIT).await);
    }
}
