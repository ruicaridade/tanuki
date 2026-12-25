use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use serde_json::Value;
use tanuki_protocol::{Assignment, HarnessResult};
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
        let codex = Codex::new(folder.path().join("workspaces"))
            .with_executable(program)
            .with_account(folder.path().join("account"));

        Self { core: FakeCore::start().await, folder, codex }
    }

    async fn run(&self, change: impl FnOnce(&mut Assignment)) -> Result<HarnessResult> {
        let mut job = assignment("codex", &["read", "edit"]);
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
    assert_eq!(thread["sandbox"], "workspace-write");
    assert_eq!(thread["config"]["features.shell_tool"], false);
    assert_eq!(thread["config"]["features.apps"], false);
    assert_eq!(thread["config"]["features.plugins"], false);
    assert_eq!(
        thread["config"]["mcp_servers.tanuki"]["http_headers"]["Authorization"],
        format!("Bearer {TOOLS_TOKEN}")
    );
    assert_eq!(run.request("turn/steer").unwrap()["input"][0]["text"], "And tomorrow?");
    assert!(run.received().iter().any(|message| message["error"]["message"] == "Request denied"));
    let environment = fs::read_to_string(run.folder.path().join("environment")).unwrap();
    assert!(!environment.contains("TANUKI_"));
}

#[tokio::test]
async fn codex_reads_the_login_but_no_other_settings() {
    let run = Run::prepare(WORKING).await;
    let account = run.folder.path().join("account");
    fs::create_dir(&account).unwrap();
    fs::write(account.join("auth.json"), "login").unwrap();
    fs::write(account.join("config.toml"), "model = 'other'").unwrap();
    run.core.steer(&["And tomorrow?"]);

    run.run(|_| {}).await.unwrap();

    let home = run.folder.path().join("workspaces/codex");
    let environment = fs::read_to_string(run.folder.path().join("environment")).unwrap();
    assert!(environment.lines().any(|line| line == format!("CODEX_HOME={}", home.display())));
    assert_eq!(fs::read_to_string(home.join("auth.json")).unwrap(), "login");
    assert!(home.join("sessions").is_dir() && !home.join("config.toml").exists());
    assert_eq!(fs::metadata(&home).unwrap().permissions().mode() & 0o777, 0o700);

    let thread = run.request("thread/start").unwrap();
    let folder = thread["cwd"].as_str().unwrap();
    assert_eq!(thread["config"]["projects"][folder]["trust_level"], "untrusted");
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

    assert!(timeout(Duration::from_millis(500), run.run(|_| {})).await.is_err());

    let interrupted = async {
        while run.request("turn/interrupt").is_none() {
            sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(Duration::from_secs(5), interrupted).await.unwrap();
}
