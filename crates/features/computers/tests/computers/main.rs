mod local_host;

use std::os::unix::fs::symlink;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::json;
use sqlx::query_scalar;
use tanuki::axum::http::Method;
use tanuki::bytes::Bytes;
use tanuki::clock::utc_now;
use tanuki::plugin::Sandbox;
use tanuki::plugin::{ComputerUse, Computers};
use tanuki::prelude::*;
use tanuki::protocol::{ComputerIsolation, ComputerReadiness, IsolationPolicy, JobKind, JobStart, JobStatus};
use tanuki::services::{Command, Computer, ComputerReply, ComputerRequest, WorkspaceError, WorkspaceFiles};
use tanuki::turn::TurnWorkspace;
use tanuki_computers::{BotComputers, ComputerService, ComputersSettings};
use tanuki_testing::rehearsal::SECRET_KEY;
use tanuki_testing::rooms::RoomMessageReceived;
use tanuki_testing::{Database, Running, Shutdown, Tanuki, emit, scope, settings};
use tokio::time::{sleep, timeout};

use crate::local_host::{LocalHost, TOKEN};

const PATIENCE: Duration = Duration::from_secs(20);
const PAUSE: Duration = Duration::from_millis(50);
const ROOMY: u64 = 1 << 30;

struct Office {
    running: Running,
    host: Arc<LocalHost>,
    database: Database,
    awake_limit: u32,
}

fn plugin(host: &Arc<LocalHost>, awake_limit: u32) -> BotComputers {
    let settings = json!({ "adapter_url": host.url(), "adapter_token": TOKEN, "awake_limit": awake_limit });
    let settings: ComputersSettings = serde_json::from_value(settings).unwrap();
    BotComputers::new(settings)
}

async fn start(database: &Database, host: &Arc<LocalHost>, awake_limit: u32) -> Running {
    let tanuki = || {
        let mut settings = settings(&database.url);
        settings.secret_key = Some(SECRET_KEY.into());
        Tanuki::new(settings).unwrap().plugin(plugin(host, awake_limit))
    };
    tanuki().migrate().await.unwrap();
    tanuki().start().await.unwrap()
}

impl Office {
    async fn open(awake_limit: u32, disk_bytes: u64) -> Self {
        let database = Database::create().await;
        let host = LocalHost::start(disk_bytes).await;
        let running = start(&database, &host, awake_limit).await;
        Self { running, host, database, awake_limit }
    }

    async fn restart(self) -> Self {
        let Self { running, host, database, awake_limit } = self;
        running.stop(Shutdown::Interrupted).await;
        let running = start(&database, &host, awake_limit).await;
        Self { running, host, database, awake_limit }
    }

    async fn turn(&self, bot_id: Uuid) -> ComputerUse {
        let turn_id = emit(&self.running, fired("test.turn")).await;
        ComputerUse { bot_id, turn_id, policy: IsolationPolicy::default() }
    }

    fn computer(&self, wanted: ComputerUse) -> Arc<dyn Computer> {
        plugin(&self.host, self.awake_limit).open(&self.running.context, wanted)
    }

    async fn wake(&self, wanted: ComputerUse) -> Arc<dyn Computer> {
        let computer = self.computer(wanted);
        eventually("the computer never woke", async || {
            computer.wake().await.unwrap() == ComputerReadiness::Ready
        })
        .await;
        computer
    }

    async fn finish(&self, wanted: ComputerUse) {
        let message = RoomMessageReceived { room: wanted.bot_id.to_string(), private: false };
        let turn = message.request(wanted.bot_id, wanted.turn_id).turn;
        let scope = scope(&self.running);
        let started = scope.events().get(wanted.turn_id).await.unwrap().unwrap();
        let ended = BotTurnFailed { turn, usage: None, reason: "The test is over".to_owned() };

        scope.events().emit(ended.draft().caused_by(&started.envelope)).await.unwrap();
        scope.db().commit().await.unwrap();
        eventually("the turn was never released", async || self.uses(wanted.turn_id).await == 0).await;
    }

    async fn tend(&self) {
        emit(&self.running, fired("computers.tend")).await;
    }

    async fn uses(&self, turn_id: Uuid) -> i64 {
        let find = "SELECT count(*) FROM computers_uses WHERE turn_id = $1";
        query_scalar(find).bind(turn_id).fetch_one(scope(&self.running).db()).await.unwrap()
    }

    async fn state(&self, bot_id: Uuid) -> Option<String> {
        let find = "SELECT state FROM computers WHERE bot_id = $1";
        query_scalar(find).bind(bot_id).fetch_optional(scope(&self.running).db()).await.unwrap()
    }

    async fn emitted(&self, name: &str) -> i64 {
        let find = "SELECT count(*) FROM events WHERE type = $1";
        query_scalar(find).bind(name).fetch_one(scope(&self.running).db()).await.unwrap()
    }

    async fn close(self) {
        self.running.stop(Shutdown::Drained).await;
    }
}

fn fired(name: &str) -> ScheduleFired {
    ScheduleFired { name: name.to_owned(), at: utc_now() }
}

async fn eventually(problem: &str, mut check: impl AsyncFnMut() -> bool) {
    let waited = timeout(PATIENCE, async {
        while !check().await {
            sleep(PAUSE).await;
        }
    });
    waited.await.expect(problem);
}

async fn run(computer: &dyn Computer, turn: Uuid, kind: JobKind, script: &str) -> JobStatus {
    let start = JobStart {
        arguments: ["sh", "-c", script].map(str::to_owned).into(),
        turn: Some(turn),
        kind,
        ..JobStart::default()
    };
    let path = format!("jobs/{}", Uuid::new_v4());
    let body = serde_json::to_vec(&start).unwrap().into();
    let reply = computer.send(ComputerRequest { method: Method::PUT, path, body }).await.unwrap();
    assert!(reply.status.is_success(), "{}", String::from_utf8_lossy(&reply.body));
    serde_json::from_slice(&reply.body).unwrap()
}

fn is_alive(process: u32) -> bool {
    Path::new(&format!("/proc/{process}")).exists()
}

fn name(bot_id: Uuid) -> String {
    format!("bot-{}", bot_id.simple())
}

#[tokio::test]
async fn files_survive_a_crash_of_the_computer() {
    let office = Office::open(1, ROOMY).await;
    let bot = Uuid::now_v7();
    let first = office.turn(bot).await;
    let computer = office.wake(first).await;
    run(&*computer, first.turn_id, JobKind::Command, "echo kept > note").await;
    let note = office.host.home(&name(bot)).await.join("note");
    eventually("the note was never written", async || note.exists()).await;

    office.host.crash(&name(bot)).await;
    office.tend().await;
    eventually("nobody noticed the crash", async || office.state(bot).await.as_deref() == Some("ASLEEP"))
        .await;

    office.wake(office.turn(bot).await).await;
    assert_eq!(std::fs::read_to_string(note).unwrap(), "kept\n");
    office.close().await;
}

#[tokio::test]
async fn background_work_keeps_a_computer_when_another_bot_waits() {
    let office = Office::open(1, ROOMY).await;
    let (busy, other) = (Uuid::now_v7(), Uuid::now_v7());
    let turn = office.turn(busy).await;
    let computer = office.wake(turn).await;
    let job = run(&*computer, turn.turn_id, JobKind::Background, "sleep 300").await;
    office.finish(turn).await;

    let waiting = office.turn(other).await;
    let wanted = office.computer(waiting);
    assert_eq!(wanted.wake().await.unwrap(), ComputerReadiness::Waiting);
    eventually("nobody heard about the wait", async || office.emitted("computers.wake.delayed").await == 1)
        .await;
    assert!(is_alive(job.process));
    assert_eq!(office.host.running().await, [name(busy)]);

    run_kill(job.process);
    eventually("the job is still there", async || !is_alive(job.process)).await;
    office.tend().await;
    office.wake(waiting).await;
    assert_eq!(office.host.running().await, [name(other)]);
    office.close().await;
}

fn run_kill(process: u32) {
    let killed = std::process::Command::new("kill").args(["-KILL", "--", &format!("-{process}")]).status();
    assert!(killed.unwrap().success());
}

#[tokio::test]
async fn a_turn_that_arrives_during_the_check_keeps_its_computer() {
    let office = Office::open(1, ROOMY).await;
    let (idle, other) = (Uuid::now_v7(), Uuid::now_v7());
    let first = office.turn(idle).await;
    office.wake(first).await;
    office.finish(first).await;

    office.host.examinations.send_replace(false);
    let checks = office.host.examined();
    let waiting = office.computer(office.turn(other).await);
    assert_eq!(waiting.wake().await.unwrap(), ComputerReadiness::Waiting);
    eventually("the idle computer was never checked", async || office.host.examined() > checks).await;

    let second = office.turn(idle).await;
    assert_eq!(office.computer(second).wake().await.unwrap(), ComputerReadiness::Ready);
    office.host.examinations.send_replace(true);

    eventually("the other bot was never told", async || office.emitted("computers.wake.delayed").await == 1)
        .await;
    assert_eq!(office.host.running().await, [name(idle)]);
    assert_eq!(office.state(idle).await.as_deref(), Some("AWAKE"));

    office.finish(second).await;
    eventually("the other bot never got its turn", async || {
        waiting.wake().await.unwrap() == ComputerReadiness::Ready
    })
    .await;
    office.close().await;
}

#[tokio::test]
async fn a_waiting_turn_gets_its_computer_after_core_restarts() {
    let office = Office::open(1, ROOMY).await;
    let (first, second) = (office.turn(Uuid::now_v7()).await, office.turn(Uuid::now_v7()).await);
    office.wake(first).await;
    assert_eq!(office.computer(second).wake().await.unwrap(), ComputerReadiness::Waiting);

    let office = office.restart().await;
    assert_eq!(office.computer(first).wake().await.unwrap(), ComputerReadiness::Ready);
    assert_eq!(office.computer(second).wake().await.unwrap(), ComputerReadiness::Waiting);

    office.finish(first).await;
    office.wake(second).await;
    assert_eq!(office.host.running().await, [name(second.bot_id)]);
    office.close().await;
}

#[tokio::test]
async fn a_program_whose_turn_ended_with_core_is_stopped() {
    let office = Office::open(1, ROOMY).await;
    let turn = office.turn(Uuid::now_v7()).await;
    let computer = office.wake(turn).await;
    let program = run(&*computer, turn.turn_id, JobKind::Piped, "sleep 300").await;
    let server = run(&*computer, turn.turn_id, JobKind::Background, "sleep 300").await;

    let office = office.restart().await;
    assert!(is_alive(program.process));
    office.finish(turn).await;

    eventually("the program outlived its turn", async || !is_alive(program.process)).await;
    assert!(is_alive(server.process));
    office.close().await;
}

#[tokio::test]
async fn a_full_disk_is_reported_and_can_be_reset() {
    let office = Office::open(1, 1 << 20).await;
    let bot = Uuid::now_v7();
    let turn = office.turn(bot).await;
    let computer = office.wake(turn).await;
    run(&*computer, turn.turn_id, JobKind::Command, "head -c 3000000 /dev/zero > big").await;
    let big = office.host.home(&name(bot)).await.join("big");
    eventually("the file never grew", async || big.metadata().is_ok_and(|file| file.len() == 3_000_000))
        .await;

    office.tend().await;
    eventually("nobody heard about the disk", async || office.emitted("computers.disk.filled").await == 1)
        .await;
    office.finish(turn).await;

    let scope = scope(&office.running);
    scope.get::<ComputerService>().await.unwrap().restart(bot, true).await.unwrap();
    scope.db().commit().await.unwrap();
    eventually("the computer was never reset", async || office.state(bot).await.is_none()).await;
    assert!(!big.exists());

    let again = office.turn(bot).await;
    let computer = office.wake(again).await;
    run(&*computer, again.turn_id, JobKind::Command, "true").await;
    office.close().await;
}

#[tokio::test]
async fn a_computer_that_cannot_start_is_explained_and_tried_again_later() {
    let office = Office::open(1, ROOMY).await;
    let bot = Uuid::now_v7();
    office.host.refuse(Some("no node has room for it")).await;

    let turn = office.turn(bot).await;
    let computer = office.computer(turn);
    let mut readiness = computer.wake().await.unwrap();
    eventually("the wake never ended", async || {
        readiness = computer.wake().await.unwrap();
        readiness != ComputerReadiness::Starting
    })
    .await;
    let ComputerReadiness::Refused { reason } = readiness else { panic!("{readiness:?}") };
    assert!(reason.contains("no node has room for it"), "{reason}");
    assert_eq!(office.emitted("computers.wake.refused").await, 1);

    office.host.refuse(None).await;
    office.wake(office.turn(bot).await).await;
    office.close().await;
}

#[tokio::test]
async fn a_bot_that_needs_a_virtual_machine_never_runs_in_less() {
    let office = Office::open(1, ROOMY).await;
    let mut turn = office.turn(Uuid::now_v7()).await;
    turn.policy.computer = ComputerIsolation::Vm;

    let computer = office.computer(turn);
    eventually("the bot was never refused", async || {
        matches!(computer.wake().await.unwrap(), ComputerReadiness::Refused { .. })
    })
    .await;
    assert!(office.host.running().await.is_empty());
    office.close().await;
}

#[tokio::test]
async fn a_turn_reads_and_writes_files_on_a_computer_that_sleeps() {
    let office = Office::open(1, ROOMY).await;
    let turn = office.turn(Uuid::now_v7()).await;
    let computer = office.computer(turn);
    let early = ComputerRequest { method: Method::GET, path: "health".to_owned(), body: Bytes::new() };
    let error = computer.send(early).await.unwrap_err();
    assert!(matches!(error.find(), Some(WorkspaceError::Asleep)));

    let files = TurnWorkspace::default();
    files.open(computer, turn);
    files.write("reports/summary.txt", Bytes::from_static(b"done")).await.unwrap();
    assert_eq!(files.read("reports/summary.txt", 100).await.unwrap(), "done");
    assert!(files.read("reports/summary.txt", 2).await.is_err());

    let home = office.host.home(&office.host.running().await[0]).await;
    let outside = tempfile::tempdir().unwrap();
    let secret = outside.path().join("secret");
    std::fs::write(&secret, "secret").unwrap();
    symlink(&secret, home.join("link")).unwrap();
    symlink(outside.path(), home.join("folder")).unwrap();
    let above = format!("../{}/secret", outside.path().file_name().unwrap().display());
    assert_eq!(std::fs::read(home.join(&above)).unwrap(), b"secret");

    for path in [above.as_str(), secret.to_str().unwrap(), "link", "folder/secret", "/proc/self/environ"] {
        assert!(files.read(path, 10_000).await.is_err(), "{path} was read");
    }
    for path in [above.as_str(), secret.to_str().unwrap(), "folder/secret", "folder/new"] {
        assert!(files.write(path, Bytes::from_static(b"changed")).await.is_err(), "{path} was written");
    }
    assert_eq!(std::fs::read(&secret).unwrap(), b"secret");
    assert!(!outside.path().join("new").exists());

    office.close().await;
}

#[tokio::test]
async fn code_that_never_stops_printing_is_stopped() {
    let office = Office::open(1, ROOMY).await;
    let workspace = plugin(&office.host, 1).workflow_workspace(&scope(&office.running)).await.unwrap();
    let home = office.host.home(&office.host.running().await[0]).await;

    let script = "echo $$ > process; exec yes".to_owned();
    let command = Command { arguments: vec!["sh".into(), "-c".into(), script], ..Command::default() };
    let error = timeout(PATIENCE, workspace.run(command)).await.unwrap().unwrap_err();
    assert!(error.to_string().contains("printed more than 1048576 bytes"), "{error}");

    let process = std::fs::read_to_string(home.join("process")).unwrap().trim().parse().unwrap();
    eventually("the code is still running", async || !is_alive(process)).await;
    workspace.close().await.unwrap();
    assert!(office.host.running().await.is_empty());
    office.close().await;
}

#[derive(Default)]
struct Deaf(AtomicUsize);

#[async_trait]
impl Computer for Deaf {
    async fn wake(&self) -> Result<ComputerReadiness> {
        Ok(ComputerReadiness::Ready)
    }

    async fn send(&self, _request: ComputerRequest) -> Result<ComputerReply> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Err(WorkspaceError::Asleep.into())
    }
}

#[tokio::test(start_paused = true)]
async fn a_computer_that_is_up_but_never_answers_is_given_up() {
    let computer = Arc::new(Deaf::default());
    let files = TurnWorkspace::default();
    let wanted =
        ComputerUse { bot_id: Uuid::now_v7(), turn_id: Uuid::now_v7(), policy: IsolationPolicy::default() };
    files.open(computer.clone(), wanted);

    let error = timeout(Duration::from_secs(120), files.read("note", 10)).await.unwrap().unwrap_err();
    assert!(error.to_string().contains("doesn't answer"), "{error}");
    assert!(computer.0.load(Ordering::SeqCst) < 100);
}
