use std::fs;
use std::time::Duration;

use serde_json::Value;
use tanuki_protocol::{Assignment, COMPUTER_HOME, HarnessResult};
use tanuki_worker::Result;
use tanuki_worker::harnesses::Harness;
use tanuki_worker::harnesses::codex::Codex;
use tempfile::TempDir;
use tokio::time::{sleep, timeout};

use crate::fake_core::FakeCore;
use crate::fakes::{TOOLS_TOKEN, assignment, script};

const FAKE: &str = r#"
here=$(dirname "$0")
env > "$here/environment"
while read -r message; do
  printf '%s\n' "$message" >> "$here/received"
  id=$(printf '%s' "$message" | sed -n 's/^{"id":\([0-9]*\),.*/\1/p')
  case $message in
    *'"method":"thread/start"'*|*'"method":"thread/resume"'*)
      echo '{"id":99,"method":"item/tool/requestUserInput","params":{}}'
      echo "{\"id\":$id,\"result\":{\"thread\":{\"id\":\"t1\"}}}";;
    *'"method":"turn/start"'*)
      echo "{\"id\":$id,\"result\":{\"turn\":{\"id\":\"u1\"}}}"
      turn;;
    *'"method":"turn/steer"'*)
      echo '{"method":"item/completed","params":{"threadId":"t1","turnId":"u1","item":{"type":"agentMessage","text":"Rain."}}}'
      echo "{\"id\":$id,\"result\":{}}"
      echo '{"method":"turn/completed","params":{"threadId":"t1","turn":{"id":"u1","status":"completed"}}}';;
    *'"id":'*'"method":'*) echo "{\"id\":$id,\"result\":{}}";;
  esac
done
"#;
const WORKING: &str = r#"
turn() {
  echo '{"method":"item/completed","params":{"threadId":"t1","turnId":"u1","item":{"type":"agentMessage","text":"Looking.","phase":"commentary"}}}'
  for repeat in 1 2; do
    echo '{"method":"thread/tokenUsage/updated","params":{"threadId":"t1","turnId":"u1","tokenUsage":{"last":{"inputTokens":7,"outputTokens":3,"cachedInputTokens":2},"total":{"inputTokens":7,"outputTokens":3,"cachedInputTokens":2}}}}'
  done
  echo '{"method":"item/completed","params":{"threadId":"other","turnId":"u9","item":{"type":"agentMessage","text":"Not ours"}}}'
  echo '{"method":"item/completed","params":{"threadId":"t1","turnId":"u1","item":{"type":"mcpToolCall"}}}'
}
"#;
const SILENT: &str = "turn() { :; }\n";

struct Run {
    core: FakeCore,
    folder: TempDir,
    codex: Codex,
}

impl Run {
    async fn prepare(turn: &str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let program = script(folder.path(), "codex", &format!("{turn}{FAKE}"));
        let codex = Codex::with_program(program.to_str().unwrap());
        let core = FakeCore::start().await;
        core.computer.keep_session(".codex/sessions/2026/12/rollout-t1.jsonl");

        Self { core, folder, codex }
    }

    async fn run(&self, change: impl FnOnce(&mut Assignment)) -> Result<HarnessResult> {
        let mut job = assignment("codex", &["read", "edit"]);
        job.computer = true;
        change(&mut job);
        self.codex.run(&self.core.channel(job)).await
    }

    fn received(&self) -> Vec<Value> {
        fs::read_to_string(self.folder.path().join("received"))
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn request(&self, method: &str) -> Option<Value> {
        self.received()
            .into_iter()
            .find(|message| message["method"] == method)
            .map(|message| message["params"].clone())
    }
}

#[tokio::test]
async fn a_turn_runs_steers_and_reports_usage() {
    let run = Run::prepare(WORKING).await;
    run.core.steer(&["And tomorrow?"]);

    let result = run.run(|_| {}).await.unwrap();

    assert_eq!(result.output, "Rain.");
    assert_eq!(result.state, "t1");
    assert_eq!((result.usage.requests, result.usage.tool_calls), (1, 1));
    assert_eq!(result.messages.len(), 3);
    assert_eq!(run.core.usage().len(), 1);

    let thread = run.request("thread/start").unwrap();
    assert_eq!(thread["sandbox"], "danger-full-access");
    assert_eq!(thread["config"]["features.shell_tool"], false);
    assert_eq!(thread["config"]["features.apps"], false);
    assert_eq!(thread["config"]["features.plugins"], false);
    assert_eq!(thread["config"]["mcp_servers.tanuki"]["command"], "tanuki-computer");
    assert_eq!(thread["config"]["projects"][COMPUTER_HOME]["trust_level"], "untrusted");
    assert_eq!(run.request("turn/steer").unwrap()["input"][0]["text"], "And tomorrow?");
    assert!(run.received().iter().any(|message| message["error"]["message"] == "Request denied"));
    let environment = fs::read_to_string(run.folder.path().join("environment")).unwrap();
    assert!(!environment.contains(TOOLS_TOKEN));
}

#[tokio::test]
async fn a_saved_thread_is_resumed() {
    let run = Run::prepare(WORKING).await;
    run.core.steer(&["And tomorrow?"]);

    run.run(|job| job.state = "t1".into()).await.unwrap();

    assert_eq!(run.request("thread/resume").unwrap()["threadId"], "t1");
    assert!(run.request("thread/start").is_none());
}

#[tokio::test]
async fn an_abandoned_turn_is_interrupted() {
    let run = Run::prepare(SILENT).await;

    assert!(timeout(Duration::from_millis(1500), run.run(|_| {})).await.is_err());

    let interrupted = async {
        while run.request("turn/interrupt").is_none() {
            sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(Duration::from_secs(5), interrupted).await.unwrap();

    let stopped = async {
        while run.core.computer.jobs.census().attended > 0 {
            sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(Duration::from_secs(10), stopped).await.unwrap();
}
