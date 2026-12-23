use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use sqlx::{query, query_scalar};
use tanuki::hooks::HookWaiting;
use tanuki::prelude::*;
use tanuki_core::engine::Shutdown;
use tanuki_testing::{Database, emit, scope, start, wait_for};

const CRASH: i32 = 80;

#[event("probe.note.written")]
struct NoteWritten {
    text: String,
}

#[event("probe.note.copied")]
struct NoteCopied {
    text: String,
}

#[event("probe.posting.requested")]
struct PostingRequested {}

#[event("probe.pause.requested")]
struct PauseRequested {}

#[event("probe.errand.requested")]
struct ErrandRequested {
    waits: bool,
}

#[event("probe.rest.requested")]
struct RestRequested {}

#[event("probe.nap.requested")]
struct NapRequested {}

#[event("probe.answer.received")]
struct AnswerReceived {}

#[plugin("probe")]
#[derive(Clone, Default)]
struct Probe {
    folder: PathBuf,
    crash: bool,
}

impl Plugin for Probe {}

impl Probe {
    fn record(&self, file: &str) {
        let mut opened = OpenOptions::new().create(true).append(true).open(self.folder.join(file)).unwrap();
        writeln!(opened, "ran").unwrap();
    }

    fn crash(&self) {
        if self.crash {
            std::process::exit(CRASH);
        }
    }
}

#[hooks]
impl Probe {
    #[hook]
    async fn copy_note(&self, note: On<NoteWritten>, events: EventSink) -> Result {
        self.record("copies");
        events.emit(NoteCopied { text: note.text.clone() }.keyed(format!("copied:{}", note.id()))).await?;
        self.crash();
        Ok(())
    }

    #[hook(external_write)]
    async fn post(&self, _request: On<PostingRequested>) -> Result {
        self.record("posts");
        self.crash();
        Ok(())
    }

    #[hook(checkpointed)]
    async fn wait_for_answer(&self, request: On<PauseRequested>, context: HookContext) -> Result {
        let journal = context.checkpoints()?;
        let step = journal.next_step("ask")?;

        if journal.recorded(&step).is_none() {
            self.record("asks");
            journal.save(&step, "asked").await?;
            self.crash();
        }

        let answer = format!("answer:{}", request.id());

        if context.events.log().find(context.db(), &answer).await?.is_none() {
            return Err(HookWaiting { topic: answer }.into());
        }

        journal.next_step("done")?;
        context
            .events
            .emit(NoteCopied { text: "resumed".into() }.keyed(format!("resumed:{}", request.id())))
            .await?;
        Ok(())
    }

    #[hook(checkpointed, partition = |errand| errand.id().to_string())]
    async fn run_errand(&self, errand: On<ErrandRequested>, context: HookContext) -> Result {
        if errand.waits {
            self.record("waits");
            return Err(HookWaiting { topic: format!("never:{}", errand.id()) }.into());
        }

        let done = NoteCopied { text: "done".into() }.keyed(format!("errand:{}", errand.id()));
        context.events.emit(done).await?;
        Ok(())
    }

    #[hook(checkpointed, partition = |rest| rest.id().to_string())]
    async fn rest(&self, _rest: On<RestRequested>, context: HookContext) -> Result {
        let endless = async {
            self.record("rests");
            std::future::pending().await
        };
        context.checkpoints()?.rest(endless).await
    }

    #[hook]
    async fn nap(&self, nap: On<NapRequested>, events: EventSink) -> Result {
        self.record("naps");
        tokio::time::sleep(Duration::from_secs(2)).await;
        events.emit(NoteCopied { text: "rested".into() }.keyed(format!("nap:{}", nap.id()))).await?;
        Ok(())
    }
}

fn lines(path: &PathBuf) -> usize {
    std::fs::read_to_string(path).unwrap_or_default().lines().count()
}

fn folder() -> PathBuf {
    let folder = std::env::temp_dir().join(format!("tanuki-engine-{}", Uuid::now_v7().simple()));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

fn crash(scenario: &str, url: &str, folder: &PathBuf) -> Uuid {
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "crashing_process", "--ignored", "--nocapture"])
        .env("SCENARIO", scenario)
        .env("SCENARIO_URL", url)
        .env("SCENARIO_FOLDER", folder)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(CRASH));
    std::fs::read_to_string(folder.join("event")).unwrap().parse().unwrap()
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "started by the other tests, in its own process"]
async fn crashing_process() {
    let folder = PathBuf::from(std::env::var("SCENARIO_FOLDER").unwrap());
    let running = start(&std::env::var("SCENARIO_URL").unwrap(), |tanuki| {
        tanuki.plugin(Probe { folder: folder.clone(), crash: true })
    })
    .await;
    let id = Uuid::now_v7();
    std::fs::write(folder.join("event"), id.to_string()).unwrap();

    match std::env::var("SCENARIO").unwrap().as_str() {
        "copy" => emit(&running, NoteWritten { text: "hello".into() }.draft().identified(id)).await,
        "post" => emit(&running, PostingRequested {}.draft().identified(id)).await,
        _ => emit(&running, PauseRequested {}.draft().identified(id)).await,
    };

    tokio::time::sleep(Duration::from_secs(30)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_crash_inside_a_hook_runs_it_again_and_commits_once() {
    let (database, folder) = (Database::create().await, folder());
    let id = crash("copy", &database.url, &folder);
    let running =
        start(&database.url, |tanuki| tanuki.plugin(Probe { folder: folder.clone(), crash: false })).await;

    let copied = wait_for(&running, &format!("copied:{id}")).await;
    assert_eq!(copied.on::<NoteCopied>().unwrap().text, "hello");
    assert_eq!(copied.envelope.causation_id, Some(id));
    assert_eq!(lines(&folder.join("copies")), 2);
    running.stop(Shutdown::Drained).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_crash_inside_an_external_write_needs_reconciliation() {
    let (database, folder) = (Database::create().await, folder());
    let id = crash("post", &database.url, &folder);
    let running =
        start(&database.url, |tanuki| tanuki.plugin(Probe { folder: folder.clone(), crash: false })).await;

    let failure = wait_for(&running, &format!("tanuki.hook.failed:{id}:probe.post")).await;
    let failure = failure.on::<HookFailed>().unwrap();
    assert_eq!(failure.error, "UncertainOperationError");
    assert!(failure.operation_id.is_some());
    assert_eq!(lines(&folder.join("posts")), 1);
    running.stop(Shutdown::Drained).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_checkpointed_hook_resumes_after_a_crash_and_a_wait() {
    let (database, folder) = (Database::create().await, folder());
    let id = crash("pause", &database.url, &folder);
    let running =
        start(&database.url, |tanuki| tanuki.plugin(Probe { folder: folder.clone(), crash: false })).await;

    let answer = format!("answer:{id}");
    emit(&running, AnswerReceived {}.keyed(&answer)).await;
    running.log().resume(&format!("{id}:probe.wait_for_answer"), &answer, "once").await.unwrap();

    wait_for(&running, &format!("resumed:{id}")).await;
    assert_eq!(lines(&folder.join("asks")), 1);
    running.stop(Shutdown::Drained).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn hooks_that_wait_or_rest_leave_room_for_others() {
    const WAITING: usize = 6;

    let (database, folder) = (Database::create().await, folder());
    let running =
        start(&database.url, |tanuki| tanuki.plugin(Probe { folder: folder.clone(), crash: false })).await;
    assert!(running.context.settings.execution_concurrency < WAITING as u32);

    for _ in 0..WAITING {
        emit(&running, ErrandRequested { waits: true }).await;
        emit(&running, RestRequested {}).await;
    }

    let all_wait = tokio::time::timeout(Duration::from_secs(30), async {
        while ["waits", "rests"].iter().any(|file| lines(&folder.join(file)) < WAITING) {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    });
    all_wait.await.expect("waiting hooks held every slot");

    let errand = emit(&running, ErrandRequested { waits: false }).await;
    wait_for(&running, &format!("errand:{errand}")).await;
    running.stop(Shutdown::Interrupted).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn work_that_had_no_room_at_shutdown_runs_after_the_restart() {
    let (database, folder) = (Database::create().await, folder());
    let open =
        || start(&database.url, |tanuki| tanuki.plugin(Probe { folder: folder.clone(), crash: false }));
    let running = open().await;
    let mut naps = Vec::new();

    for _ in 0..12 {
        naps.push(emit(&running, NapRequested {}).await);
    }

    while lines(&folder.join("naps")) == 0 {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let stopping = Instant::now();
    running.stop(Shutdown::Drained).await;
    assert!(stopping.elapsed() < Duration::from_secs(15));
    assert!(lines(&folder.join("naps")) < naps.len());

    let running = open().await;

    for nap in &naps {
        wait_for(&running, &format!("nap:{nap}")).await;
    }

    assert_eq!(lines(&folder.join("naps")), naps.len());
    running.stop(Shutdown::Drained).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn nested_work_undoes_only_itself_and_opens_nothing_early() {
    let database = Database::create().await;
    let running = start(&database.url, |tanuki| tanuki).await;
    let (working, watching) = (scope(&running), scope(&running));
    let savepoints = async || {
        let find = "SELECT count(*) FROM pg_stat_activity
            WHERE datname = current_database() AND query = 'SAVEPOINT nested'";
        query_scalar::<_, i64>(find).fetch_one(watching.db()).await.unwrap()
    };
    let add = async |email: &str| {
        query("INSERT INTO users (id, email) VALUES ($1, $2)")
            .bind(Uuid::now_v7())
            .bind(email)
            .execute(working.db())
            .await?;
        Ok(())
    };
    let count = async || {
        let count = "SELECT count(*) FROM users WHERE email LIKE '%@nested.example'";
        query_scalar::<_, i64>(count).fetch_one(working.db()).await.unwrap()
    };
    let fail = async |email: &str| {
        let work = async {
            add(email).await?;
            Err::<(), _>(HookWaiting { topic: "never".to_owned() }.into())
        };
        working.db().nested(work).await.unwrap_err();
    };

    let slow = async {
        assert_eq!(savepoints().await, 0);
        Ok(())
    };
    working.db().nested(slow).await.unwrap();

    fail("alone@nested.example").await;
    assert_eq!(count().await, 0);

    add("before@nested.example").await.unwrap();
    fail("within@nested.example").await;
    assert_eq!(count().await, 1);

    working.db().nested(add("after@nested.example")).await.unwrap();
    working.db().commit().await.unwrap();
    assert_eq!(count().await, 2);

    for scope in [working, watching] {
        scope.db().rollback().await.unwrap();
    }

    running.stop(Shutdown::Drained).await;
}
