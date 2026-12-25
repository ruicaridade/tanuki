use std::fs;

use base64::prelude::{BASE64_STANDARD, Engine};
use serde_json::{Value, json};
use tanuki_protocol::Assignment;
use tanuki_worker::Result;
use tanuki_worker::harnesses::Harness;
use tanuki_worker::harnesses::claude::Claude;
use tempfile::TempDir;

use crate::fake_core::FakeCore;
use crate::fakes::{LEASE, TOOLS_TOKEN, assignment, script};

const FAKE: &str = r#"
here=$(dirname "$0")
printf '%s\n' "$@" > "$here/arguments"
env > "$here/environment"
read -r initialize; printf '%s' "$initialize" > "$here/initialize"
echo '{"type":"control_response","response":{"subtype":"success","request_id":"initialize","response":{}}}'
read -r question; printf '%s' "$question" > "$here/question"
echo '{"type":"system","subtype":"init"}'
echo '{"type":"assistant","message":{"id":"m1","usage":{"input_tokens":5,"output_tokens":2,"cache_read_input_tokens":10,"cache_creation_input_tokens":1},"content":[{"type":"tool_use"}]}}'
echo '{"type":"assistant","message":{"id":"m1","usage":{"input_tokens":5,"output_tokens":2},"content":[{"type":"text"}]}}'
echo '{"type":"control_request","request_id":"h1","request":{"subtype":"hook_callback","callback_id":"PostToolUse","input":{"hook_event_name":"PostToolUse"}}}'
read -r answer; printf '%s' "$answer" > "$here/answer"
"#;
const SUCCESS: &str = r#"
echo '{"type":"result","subtype":"success","is_error":false,"num_turns":2,"session_id":"s2","result":"Rain.","usage":{"input_tokens":9,"output_tokens":4}}'
"#;
const FAILURE: &str = r#"
echo '{"type":"result","subtype":"error_during_execution","is_error":true,"num_turns":1,"session_id":"s2"}'
"#;

struct Run {
    core: FakeCore,
    folder: TempDir,
    result: Result<tanuki_protocol::HarnessResult>,
}

impl Run {
    async fn start(ending: &str, change: impl FnOnce(&mut Assignment)) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let program = script(folder.path(), "claude", &format!("{FAKE}{ending}"));
        let core = FakeCore::start().await;
        core.steer(&["And tomorrow?"]);
        core.computer.keep_session(".claude/projects/-home-bot/s1.jsonl");
        let mut job = assignment("claude", &["read", "shell"]);
        job.computer = true;
        change(&mut job);

        let claude = Claude::with_program(program.to_str().unwrap());
        let result = claude.run(&core.channel(job)).await;
        Self { core, folder, result }
    }

    fn file(&self, name: &str) -> String {
        fs::read_to_string(self.folder.path().join(name)).unwrap()
    }

    fn json(&self, name: &str) -> Value {
        serde_json::from_str(&self.file(name)).unwrap()
    }
}

#[tokio::test]
async fn a_turn_runs_steers_and_reports_usage() {
    let manual = BASE64_STANDARD.encode("---\nname: forecasts\n---\nLook outside.");
    let run = Run::start(SUCCESS, |job| {
        job.state = "s1".into();
        job.skills = [("forecasts/SKILL.md".to_owned(), manual)].into();
    })
    .await;

    let result = run.result.as_ref().unwrap();
    assert_eq!(result.output, "Rain.");
    assert_eq!(result.state, "s2");
    assert_eq!((result.usage.requests, result.usage.tool_calls), (2, 1));
    let texts: Vec<&str> = result.messages.iter().map(|message| message.parts[0].text.as_str()).collect();
    assert_eq!(texts, ["What's the weather?", "And tomorrow?", "Rain."]);

    let usage = run.core.usage();
    assert_eq!(usage.len(), 1);
    assert_eq!((usage[0].input_tokens, usage[0].tool_calls), (16, 1));

    let context = &run.json("answer")["response"]["response"]["hookSpecificOutput"]["additionalContext"];
    let context = context.as_str().unwrap();
    assert!(context.starts_with("New messages from the people in this conversation"));
    assert!(context.ends_with("\n[\"And tomorrow?\"]"));
    assert_eq!(run.json("question")["message"]["content"], "What's the weather?");
    assert_eq!(run.json("initialize")["request"]["skills"], json!(["tanuki:forecasts"]));

    let bundle = fs::read_dir(run.core.computer.skills()).unwrap().next().unwrap().unwrap().path();
    assert!(bundle.join("skills/forecasts/SKILL.md").is_file());
    assert!(bundle.join(".claude-plugin/plugin.json").is_file());
}

#[tokio::test]
async fn claude_gets_only_what_the_bot_may_use() {
    let run = Run::start(SUCCESS, |job| job.state = "s1".into()).await;
    let arguments = run.file("arguments");

    for expected in [
        "--tools=Read,Glob,Grep,Bash",
        "--allowedTools=Read,Glob,Grep,Bash,mcp__tanuki__*",
        "--permission-mode=dontAsk",
        "--strict-mcp-config",
        "--setting-sources=",
        "--max-turns=10",
        "--resume=s1",
    ] {
        assert!(arguments.lines().any(|line| line == expected), "{expected}\n{arguments}");
    }
    assert!(!arguments.contains(LEASE) && !arguments.contains(TOOLS_TOKEN));

    let servers = arguments.lines().find_map(|line| line.strip_prefix("--mcp-config=")).unwrap();
    let servers: Value = serde_json::from_str(servers).unwrap();
    assert_eq!(servers["mcpServers"]["tanuki"], json!({"command": "tanuki-computer", "args": ["tools"]}));
    let environment = run.file("environment");
    assert!(!environment.contains(LEASE) && !environment.contains(TOOLS_TOKEN));
}

#[tokio::test]
async fn an_isolated_turn_has_no_tools_and_is_not_steered() {
    let run = Run::start(SUCCESS, |job| {
        job.isolated = true;
        job.builtin_tools.clear();
    })
    .await;

    assert!(!run.file("arguments").contains("--allowedTools"));
    assert!(!run.file("arguments").contains("--mcp-config"));
    assert_eq!(run.json("initialize")["request"]["hooks"], json!({}));
}

#[tokio::test]
async fn a_failed_turn_says_why() {
    let run = Run::start(FAILURE, |_| {}).await;

    assert_eq!(run.result.unwrap_err().to_string(), "Claude's turn failed (error_during_execution)");
}

#[tokio::test]
async fn a_lost_session_starts_over_and_says_so() {
    let run = Run::start(SUCCESS, |job| job.state = "s0".into()).await;

    let arguments = run.file("arguments");
    assert!(run.result.is_ok());
    assert!(!arguments.contains("--resume") && arguments.contains("Your earlier session"));
}

#[tokio::test]
async fn an_agent_reaches_core_tools_without_a_token() {
    const CALLING: &str = r#"
python3 - "$TANUKI_TOOLS_SOCKET" > "$here/forecast" <<'PYTHON'
import json, socket, sys
line = socket.socket(socket.AF_UNIX)
line.connect(sys.argv[1])
call = {"jsonrpc": "2.0", "id": 7, "method": "tools/call", "params": {"name": "forecast", "arguments": {"city": "Porto"}}}
line.sendall((json.dumps(call) + "\n").encode())
print(line.makefile().readline())
PYTHON
"#;
    let run = Run::start(&format!("{CALLING}{SUCCESS}"), |_| {}).await;

    assert!(run.result.is_ok());
    let answer = run.json("forecast");
    assert_eq!((&answer["id"], &answer["result"]["structuredContent"]["rain"]), (&json!(7), &json!(0.5)));
    assert_eq!(run.core.records().calls[0].arguments, json!({"city": "Porto"}));
}
