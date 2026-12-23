use std::collections::BTreeSet;
use std::fs;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use rig_core::tool::DynamicTool;
use serde_json::{Value, json};
use tanuki_protocol::{EnvironmentKind, Placement, WorkspaceKind};
use tanuki_worker::files::FileError;
use tanuki_worker::workspaces::{CodeInterpreter, Workspace, WorkspaceProvider, workspace_tools};
use tokio::time::{sleep, timeout};

use crate::fake_aws::FakeAws;

async fn open(aws: &FakeAws) -> Arc<dyn Workspace> {
    CodeInterpreter::new(&aws.configuration())
        .open("conversation-1")
        .await
        .unwrap()
}

fn tools(workspace: &dyn Workspace) -> Vec<DynamicTool> {
    let every: BTreeSet<String> = ["read", "write", "edit", "shell"].map(str::to_owned).into();
    workspace_tools(workspace, &every)
}

async fn call(tools: &[DynamicTool], name: &str, arguments: Value) -> Result<String, String> {
    let tool = tools.iter().find(|tool| tool.name().as_str() == name).unwrap();
    let answer = tool.run(arguments).await;

    answer
        .map(|output| output.render())
        .map_err(|error| error.model_output().render())
}

#[test]
fn only_the_managed_interpreter_is_offline() {
    let interpreter = CodeInterpreter::new(&crate::fake_aws::configuration("http://127.0.0.1:1"));
    let offline = Placement {
        environment: EnvironmentKind::Local,
        workspace: WorkspaceKind::CodeInterpreter,
        offline: true,
    };

    assert!(interpreter.supports(offline));
    assert!(!interpreter.supports(Placement::default()));
    assert!(!interpreter.with_identifier("custom-1").supports(offline));
}

#[tokio::test]
async fn the_file_tools_and_shell_share_one_sandbox() {
    let aws = FakeAws::start().await;
    let workspace = open(&aws).await;
    let tools = tools(workspace.as_ref());
    fs::write(aws.folder().join(".hidden"), "").unwrap();

    let note = json!({"path": "notes/it's.txt", "content": "one\ntwo\n"});
    call(&tools, "write", note).await.unwrap();
    let edit = json!({"path": "notes/it's.txt", "edits": [{"old_text": "two", "new_text": "três"}]});
    call(&tools, "edit", edit).await.unwrap();

    let read = call(&tools, "read", json!({"path": "notes/it's.txt"}))
        .await
        .unwrap();
    assert!(read.contains("one") && read.contains("três"), "{read}");
    let listed = call(&tools, "list", json!({})).await.unwrap();
    assert!(
        listed.contains("notes/it's.txt") && !listed.contains(".hidden"),
        "{listed}"
    );
    let found = call(&tools, "search", json!({"pattern": "tr.s", "glob": "*.txt"}))
        .await
        .unwrap();
    assert!(found.contains("it's.txt:2"), "{found}");
    let printed = call(
        &tools,
        "shell",
        json!({"command": "cat it*; echo oops >&2; exit 3", "cwd": "notes"}),
    )
    .await
    .unwrap();
    assert_eq!(printed, "one\ntrês\noops\n[exit code 3]");

    let missing = call(&tools, "read", json!({"path": "none.txt"}))
        .await
        .unwrap_err();
    assert!(missing.contains("no such file"), "{missing}");
    assert_eq!(aws.records().started, 1);
}

#[tokio::test]
async fn shared_files_stay_inside_the_sandbox_folder() {
    let aws = FakeAws::start().await;
    let files = open(&aws).await.files();
    let large = Bytes::from(vec![7; 100_000]);

    files.write("reports/large.bin", large.clone()).await.unwrap();

    assert_eq!(files.read("reports/large.bin", 100_000).await.unwrap(), large);
    assert!(files.exists("reports/large.bin").await.unwrap());
    assert!(!files.exists("reports/none.bin").await.unwrap());
    assert!(matches!(
        files.read("reports/large.bin", 10).await,
        Err(FileError::TooLarge(10))
    ));
    assert!(matches!(
        files.read("reports", 10).await,
        Err(FileError::NotAFile)
    ));
    assert!(matches!(
        files.read("../outside", 10).await,
        Err(FileError::Outside)
    ));
}

#[tokio::test]
async fn a_slow_command_times_out() {
    let aws = FakeAws::start().await;
    let tools = tools(open(&aws).await.as_ref());

    let slow = call(&tools, "shell", json!({"command": "sleep 5", "timeout_secs": 1})).await;

    assert_eq!(slow.unwrap_err(), "the command ran longer than 1 seconds");
}

#[tokio::test]
async fn an_abandoned_command_is_killed() {
    let aws = FakeAws::start().await;
    let tools = tools(open(&aws).await.as_ref());
    let command = json!({"command": "echo $$ > running; sleep 1; echo late > late"});

    let abandoned = timeout(Duration::from_millis(400), call(&tools, "shell", command)).await;
    assert!(abandoned.is_err());
    sleep(Duration::from_millis(1200)).await;

    assert!(aws.folder().join("running").exists());
    assert!(!aws.folder().join("late").exists());
}

#[tokio::test]
async fn the_session_stops_when_the_workspace_closes_or_is_dropped() {
    let aws = FakeAws::start().await;
    let unused = open(&aws).await;
    let closed = open(&aws).await;
    let dropped = open(&aws).await;
    closed.files().exists("a").await.unwrap();
    dropped.files().exists("a").await.unwrap();

    unused.close().await;
    closed.close().await;
    assert_eq!(aws.records().stopped, 1);

    drop(dropped);
    sleep(Duration::from_millis(200)).await;
    let records = aws.records();
    assert_eq!((records.started, records.stopped), (2, 2));
}

#[tokio::test]
async fn a_lost_session_is_named() {
    let aws = FakeAws::start().await;
    let files = open(&aws).await.files();
    files.exists("a").await.unwrap();
    aws.records().gone = true;

    let lost = files.exists("a").await.unwrap_err();

    assert_eq!(lost.to_string(), "the sandbox session is gone");
}
