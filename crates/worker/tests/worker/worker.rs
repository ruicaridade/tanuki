use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use tanuki_protocol::{Assignment, HarnessResult, Progress, TurnUsage};
use tanuki_worker::channel::Channel;
use tanuki_worker::harness::Harness;
use tanuki_worker::settings::WorkerSettings;
use tanuki_worker::worker::{RuntimeWorker, Shutdown};
use tanuki_worker::{Result, WorkerError};
use tokio::time::{sleep, timeout};
use tokio_util::sync::CancellationToken;

use crate::fake_core::FakeCore;
use crate::fakes::{MODEL, TOKEN, assignment};

const PATIENCE: Duration = Duration::from_secs(5);

struct Echo(Duration);

#[async_trait]
impl Harness for Echo {
    async fn run(&self, channel: &Channel) -> Result<HarnessResult> {
        sleep(self.0).await;

        Ok(HarnessResult {
            output: channel.assignment().text.clone(),
            usage: TurnUsage::ZERO,
            messages: Vec::new(),
            state: "session".into(),
        })
    }
}

async fn worker(core: &FakeCore, delay: Duration) -> Result<RuntimeWorker> {
    let models = format!("[\"{MODEL}\"]");
    let settings = WorkerSettings::parse(
        [("url", core.url.as_str()), ("token", TOKEN), ("provider", "example"), ("models", &models)]
            .map(|(name, value)| (name.to_owned(), value.to_owned())),
    )?;

    RuntimeWorker::new(settings, Arc::new(Echo(delay))).await
}

async fn queued(change: impl FnOnce(&mut Assignment)) -> FakeCore {
    let core = FakeCore::start().await;
    let mut job = assignment("example", &[]);
    change(&mut job);
    core.records().assignments.push_back(job);
    core
}

#[tokio::test]
async fn a_claimed_turn_is_started_and_completed() {
    let core = queued(|_| {}).await;
    let worker = worker(&core, Duration::ZERO).await.unwrap();

    assert!(worker.once(&CancellationToken::new()).await.unwrap());
    assert!(!worker.once(&CancellationToken::new()).await.unwrap());

    assert_eq!(core.records().events[0], Progress::Started);
    assert_eq!(core.result().unwrap().output, "What's the weather?");
    assert_eq!(core.records().registrations[0].runtime, "example");
}

#[tokio::test]
async fn an_assignment_for_another_worker_is_refused() {
    let changes: [fn(&mut Assignment); 3] =
        [|job| job.model = "other".to_owned(), |job| job.runtime = "other".to_owned(), |job| job.version = 3];

    for change in changes {
        let core = queued(change).await;
        let refused = worker(&core, Duration::ZERO).await.unwrap().once(&CancellationToken::new()).await;

        assert!(matches!(refused, Err(WorkerError::Mismatch(_))));
        assert!(core.records().events.is_empty());
    }
}

#[tokio::test]
async fn a_turn_that_takes_too_long_is_interrupted() {
    let core = queued(|job| job.timeout = 0.05).await;
    let slow = worker(&core, PATIENCE).await.unwrap();

    let failure = slow.once(&CancellationToken::new()).await;

    assert!(matches!(failure, Err(WorkerError::TimedOut)));
    assert_eq!(core.records().events, [Progress::Started, Progress::Interrupted]);
}

#[tokio::test]
async fn draining_finishes_the_running_turn_and_claims_no_other() {
    let core = queued(|_| {}).await;
    core.records().assignments.push_back(assignment("example", &[]));
    let worker = worker(&core, Duration::from_millis(200)).await.unwrap();
    let shutdown = Shutdown::default();

    let drain = async {
        while !core.has(&Progress::Started) {
            sleep(Duration::from_millis(5)).await;
        }
        shutdown.draining.cancel();
    };
    timeout(PATIENCE, async { tokio::join!(worker.serve(&shutdown), drain) }).await.unwrap();

    assert!(core.result().is_some());
    assert_eq!(core.records().assignments.len(), 1);
}

#[tokio::test]
async fn stopping_interrupts_the_running_turn() {
    let core = queued(|_| {}).await;
    let worker = worker(&core, PATIENCE).await.unwrap();
    let shutdown = Shutdown::default();

    let stop = async {
        while !core.has(&Progress::Started) {
            sleep(Duration::from_millis(5)).await;
        }
        shutdown.stopping.cancel();
    };
    timeout(PATIENCE, async { tokio::join!(worker.serve(&shutdown), stop) }).await.unwrap();

    assert_eq!(core.records().events, [Progress::Started, Progress::Interrupted]);
}
