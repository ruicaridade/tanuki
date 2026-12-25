use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde_json::json;
use sqlx::query;
use tanuki::error::Unexpected;
use tanuki::prelude::*;
use tanuki::protocol::{CALL_ID_META, HarnessResult, TurnUsage};
use tanuki::queries::{bot as bots, user as users};
use tanuki::schema::bot::{BotMessageCreate, BotMessageDetail, BotMessageStatus};
use tanuki::schema::mcp::McpRequest;
use tanuki::services::BotConversation;
use tanuki::turn::HarnessTurn;
use tanuki_core::Running;
use tanuki_core::engine::Shutdown;
use tanuki_testing::rehearsal::say;
use tanuki_testing::{Database, bot, scope, start};
use tokio::fs::{OpenOptions, read_to_string, write};
use tokio::io::AsyncWriteExt;

const CRASH: i32 = 80;

#[derive(Clone, Copy, Debug, PartialEq, strum::EnumString, strum::IntoStaticStr)]
enum Phase {
    During,
    Between,
    After,
    Interrupted,
    Resume,
}

#[schema]
struct Receipt {
    operation_id: Uuid,
}

#[event("test.record.written")]
struct Written {
    operation_id: Uuid,
}

#[derive(Clone)]
struct Writer {
    folder: PathBuf,
    phase: Phase,
}

#[tools("test")]
impl Writer {
    #[tool("Record a write")]
    async fn record_write(&self, context: &ToolContext) -> Result<Receipt> {
        let operation_id = context.operation_id.expect("an external write has an operation");
        append(&self.folder.join("writes"), &operation_id.to_string()).await?;

        if self.phase == Phase::During {
            std::process::exit(CRASH);
        }

        context.events.emit(Written { operation_id }.keyed(operation_id.to_string())).await?;
        Ok(Receipt { operation_id })
    }

    #[tool("Count the writes", external_write = false)]
    async fn count_writes(&self) -> Result<usize> {
        Ok(read_to_string(self.folder.join("writes")).await?.lines().count())
    }
}

#[plugin("test", roles(Runtime))]
#[derive(Clone)]
struct Provider {
    folder: PathBuf,
    phase: Phase,
}

impl Default for Provider {
    fn default() -> Self {
        Self { folder: PathBuf::new(), phase: Phase::Resume }
    }
}

#[async_trait]
impl Plugin for Provider {
    fn permissions(&self) -> Vec<ToolPermission> {
        Writer::permissions()
    }

    async fn turn(&self, _: &Scope, _: &ToolContext) -> Result<PluginTurn> {
        let phase = self.phase;
        let writer = Writer { folder: self.folder.clone(), phase };

        Ok(PluginTurn::default().tool(Arc::new(writer)).on_finish(async move |_| {
            if phase == Phase::After {
                std::process::exit(CRASH);
            }

            Ok(())
        }))
    }
}

#[async_trait]
impl Runtime for Provider {
    fn models(&self) -> Vec<ModelChoice> {
        vec![ModelChoice {
            model_id: "model".to_owned(),
            name: "Model".to_owned(),
            summary: String::new(),
            best_for: String::new(),
            alternatives: Vec::new(),
            deprecated: false,
        }]
    }

    async fn dispatch(&self, turn: &HarnessTurn) -> Result<HarnessResult> {
        turn.journal.resume(0);

        if let Some(steer) = &turn.steer {
            steer().await?;
        }

        let step = turn.journal.next_step("model")?;
        let resumed = turn.journal.recorded(&step).is_some();

        if !resumed {
            append(&self.folder.join("models"), "request").await?;
            turn.journal.save(&step, "answered").await?;
        }

        self.call(turn, "record_write").await?;

        match self.phase {
            Phase::Between => std::process::exit(CRASH),
            Phase::Interrupted if !resumed => {
                return Err(Unexpected::new("the worker was interrupted").into());
            }
            Phase::Interrupted | Phase::During | Phase::After | Phase::Resume => {}
        }

        self.call(turn, "count_writes").await?;
        say(turn, "done").await?;
        let usage = TurnUsage { requests: 1, ..TurnUsage::default() };
        Ok(HarnessResult { output: "done".to_owned(), usage, messages: Vec::new(), state: json!(null) })
    }
}

impl Provider {
    async fn call(&self, turn: &HarnessTurn, tool: &str) -> Result {
        let request: McpRequest = serde_json::from_value(json!({
            "jsonrpc": "2.0",
            "id": Uuid::now_v7(),
            "method": "tools/call",
            "params": { "name": tool, "arguments": {}, "_meta": { CALL_ID_META: tool } },
        }))?;
        let response = turn.tools.answer(request).await?.expect("a call has an answer");
        let answered = response.result.as_ref().is_some_and(|result| result["isError"] == json!(false));

        if answered { Ok(()) } else { Err(Unexpected::new(format!("{response:?}")).into()) }
    }
}

async fn append(path: &Path, line: &str) -> Result {
    let mut file = OpenOptions::new().create(true).append(true).open(path).await?;
    file.write_all(format!("{line}\n").as_bytes()).await?;
    file.flush().await?;
    Ok(())
}

struct Worker {
    database: Database,
    folder: PathBuf,
}

impl Worker {
    async fn new() -> Self {
        let folder = std::env::temp_dir().join(format!("tanuki-recovery-{}", Uuid::now_v7().simple()));
        std::fs::create_dir_all(&folder).unwrap();
        Self { database: Database::create().await, folder }
    }

    async fn crash(&self, phase: Phase) {
        let name: &'static str = phase.into();
        let mut command = Command::new(std::env::current_exe().unwrap());
        command
            .args(["--exact", "crashing_process", "--ignored", "--nocapture"])
            .env("PHASE", name)
            .env("PHASE_URL", &self.database.url)
            .env("PHASE_FOLDER", &self.folder);
        let status = tokio::task::spawn_blocking(move || command.status().unwrap()).await.unwrap();
        assert_eq!(status.code(), Some(CRASH));
    }

    async fn start(&self, phase: Phase) -> Running {
        let provider = Provider { folder: self.folder.clone(), phase };
        start(&self.database.url, |tanuki| tanuki.plugin(provider.clone())).await
    }

    async fn finish(&self, running: Running) -> BotMessageStatus {
        let saved = self.read("message").await;
        let mut ids = saved.lines().map(|id| id.parse::<Uuid>().unwrap());
        let (bot_id, user_id) = (ids.next().unwrap(), ids.next().unwrap());
        let (message_id, reply_id) = (ids.next().unwrap(), ids.next().unwrap());

        let message = read_settled(&running, bot_id, user_id, message_id).await;
        let reply = read_settled(&running, bot_id, user_id, reply_id).await;
        assert_eq!((reply.answered_by, reply.status), (Some(message_id), message.status));
        assert_eq!(self.read("writes").await.lines().count(), 1);

        let operation = self.read("writes").await.trim().to_owned();
        let written = running.log().find(scope(&running).db(), &operation).await.unwrap();
        assert_eq!(written.is_some(), message.status == BotMessageStatus::Completed);

        running.stop(Shutdown::Drained).await;
        message.status
    }

    async fn assert_completed(&self, running: Running) {
        assert_eq!(self.finish(running).await, BotMessageStatus::Completed);
        assert_eq!(self.read("models").await, "request\n");
    }

    async fn read(&self, file: &str) -> String {
        read_to_string(self.folder.join(file)).await.unwrap()
    }
}

async fn submit(running: &Running, folder: &Path) {
    let scope = scope(running);
    let db = scope.db();
    let (bot, user_id) = (bot("writer"), Uuid::now_v7());

    query("INSERT INTO users (id, email) VALUES ($1, $2)")
        .bind(user_id)
        .bind(format!("{user_id}@example.org"))
        .execute(db)
        .await
        .unwrap();
    query(
        "INSERT INTO bots (id, name, display_name, description, soul, model_id, tools, builtin, avatar)
        VALUES ($1, $2, $2, '', '', $3, '[]', false, $4)",
    )
    .bind(bot.id)
    .bind(&bot.name)
    .bind(&bot.model_id)
    .bind(&bot.avatar)
    .execute(db)
    .await
    .unwrap();
    query(
        "INSERT INTO bot_controls (bot_id, paused, approval_tools, tool_grants) VALUES ($1, false, '{}', $2)",
    )
    .bind(bot.id)
    .bind(json!([
        { "plugin": "test", "tool": "record_write", "decision": "allow" },
        { "plugin": "test", "tool": "count_writes", "decision": "allow" },
    ]))
    .execute(db)
    .await
    .unwrap();

    let user = users::get_user(db, user_id).await.unwrap();
    let conversation = scope.get::<dyn BotConversation>().await.unwrap();
    let message = BotMessageCreate { text: "write".parse().unwrap(), session_id: None };
    let message = conversation.send_message(&bot, message, &user).await.unwrap();
    let session_id = Some(message.session_id.parse().unwrap());
    let reply = BotMessageCreate { text: "follow-up".parse().unwrap(), session_id };
    let reply = conversation.send_message(&bot, reply, &user).await.unwrap();

    let ids = [bot.id, user_id, message.message_id, reply.message_id].map(|id| id.to_string());
    write(folder.join("message"), ids.join("\n")).await.unwrap();
    db.commit().await.unwrap();
}

async fn read_settled(running: &Running, bot_id: Uuid, user_id: Uuid, message_id: Uuid) -> BotMessageDetail {
    let settled = tokio::time::timeout(Duration::from_secs(40), async {
        loop {
            let scope = scope(running);
            let bot = bots::get_bot_by_id(scope.db(), bot_id).await.unwrap();
            let user = users::get_user(scope.db(), user_id).await.unwrap();
            let conversation = scope.get::<dyn BotConversation>().await.unwrap();
            let found = conversation.read_message(&bot, message_id, &user).await.unwrap();

            if found.status != BotMessageStatus::Pending {
                return found;
            }

            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    });
    settled.await.expect("the message was never answered")
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "started by the other tests, in its own process"]
async fn crashing_process() {
    let folder = PathBuf::from(std::env::var("PHASE_FOLDER").unwrap());
    let phase = std::env::var("PHASE").unwrap().parse().unwrap();
    let provider = Provider { folder: folder.clone(), phase };
    let url = std::env::var("PHASE_URL").unwrap();
    let running = start(&url, |tanuki| tanuki.plugin(provider.clone())).await;

    submit(&running, &folder).await;
    tokio::time::sleep(Duration::from_secs(40)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_crash_during_a_turn_resumes_from_its_checkpoint() {
    let worker = Worker::new().await;
    worker.crash(Phase::Between).await;
    worker.assert_completed(worker.start(Phase::Resume).await).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_crash_after_the_answer_replays_the_turn() {
    let worker = Worker::new().await;
    worker.crash(Phase::After).await;
    worker.assert_completed(worker.start(Phase::Resume).await).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_interrupted_worker_resumes_from_its_checkpoint() {
    let worker = Worker::new().await;
    let running = worker.start(Phase::Interrupted).await;
    submit(&running, &worker.folder).await;
    worker.assert_completed(running).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_crash_inside_a_write_needs_reconciliation() {
    let worker = Worker::new().await;
    worker.crash(Phase::During).await;
    let running = worker.start(Phase::Resume).await;
    assert_eq!(worker.finish(running).await, BotMessageStatus::Failed);
}
