use std::fs;
use std::process::Stdio;
use std::time::Duration;

use tokio::process::Command;
use tokio::time::{sleep, timeout};

use crate::fake_core::FakeCore;
use crate::fakes::{MODEL, TOKEN, assignment, script};

const CLAUDE: &str = r#"
env > "$(dirname "$0")/environment"
cat /proc/$PPID/environ > "$(dirname "$0")/worker" 2>&1
read -r initialize
echo '{"type":"control_response","response":{"subtype":"success","request_id":"initialize"}}'
read -r question
echo '{"type":"result","subtype":"success","is_error":false,"num_turns":1,"session_id":"s1","result":"Rain."}'
"#;

#[tokio::test]
async fn the_binary_serves_until_it_is_terminated() {
    let folder = tempfile::tempdir().unwrap();
    script(folder.path(), "claude", CLAUDE);
    let core = FakeCore::start().await;
    core.records().assignments.push_back(assignment("claude", &[]));

    let mut worker = Command::new(env!("CARGO_BIN_EXE_tanuki-worker"))
        .env_clear()
        .env("PATH", format!("{}:/usr/bin:/bin", folder.path().display()))
        .env("HOME", folder.path())
        .env("TANUKI_WORKER_URL", &core.url)
        .env("TANUKI_WORKER_TOKEN", TOKEN)
        .env("TANUKI_WORKER_HARNESS", "claude")
        .env("TANUKI_WORKER_MODELS", format!("[\"{MODEL}\"]"))
        .env("TANUKI_WORKER_WORKSPACE_DIR", folder.path().join("workspaces"))
        .stdout(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let completed = async {
        while core.result().is_none() {
            sleep(Duration::from_millis(10)).await;
        }
    };
    timeout(Duration::from_secs(10), completed).await.unwrap();

    let process = worker.id().unwrap().to_string();
    Command::new("kill").args(["-TERM", &process]).status().await.unwrap();
    let status = timeout(Duration::from_secs(10), worker.wait()).await.unwrap();

    assert!(status.unwrap().success());
    assert_eq!(core.result().unwrap().output, "Rain.");
    let environment = fs::read_to_string(folder.path().join("environment")).unwrap();
    assert!(environment.contains("HOME=") && !environment.contains("TANUKI_"));
    let worker = fs::read_to_string(folder.path().join("worker")).unwrap();
    assert!(worker.contains("Permission denied") && !worker.contains(TOKEN), "{worker}");
}
