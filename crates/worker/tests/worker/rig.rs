use std::fs;
use std::num::NonZeroU32;

use axum::http::StatusCode;
use base64::prelude::{BASE64_STANDARD, Engine};
use serde_json::{Value, json};
use tanuki_protocol::{Assignment, HarnessResult, Progress, TurnUsage};
use tanuki_worker::Result;
use tanuki_worker::harnesses::Harness;
use tanuki_worker::harnesses::rig::{Checkpoint, RigHarness, Session};
use tanuki_worker::models::BedrockModels;
use tanuki_worker::settings::ShellPaths;
use tanuki_worker::workspaces::LocalWorkspace;
use tempfile::TempDir;

use crate::fake_aws::FakeAws;
use crate::fake_core::FakeCore;
use crate::fakes::assignment;
use crate::python_sessions::{fixture, read};

const UNKNOWN_MODEL: &str = "example.model-v1:0";

struct Turn {
    core: FakeCore,
    aws: FakeAws,
    folder: TempDir,
}

impl Turn {
    async fn prepare() -> Self {
        Self {
            core: FakeCore::start().await,
            aws: FakeAws::start().await,
            folder: tempfile::tempdir().unwrap(),
        }
    }

    async fn run(&self, tools: &[&str], change: impl FnOnce(&mut Assignment)) -> Result<HarnessResult> {
        let mut job = assignment("bedrock", tools);
        change(&mut job);
        let harness = RigHarness::new(
            BedrockModels::new(&self.aws.configuration()),
            LocalWorkspace::new(self.folder.path()),
        );

        harness.run(&self.core.channel(job)).await
    }

    fn request(&self, index: usize) -> Value {
        self.aws.records().requests[index].clone()
    }

    fn tools(&self, index: usize) -> Vec<String> {
        let request = self.request(index);
        request["toolConfig"]["tools"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|tool| tool["toolSpec"]["name"].as_str().map(str::to_owned))
            .collect()
    }

    fn answers(&self, index: usize) -> Vec<Value> {
        let request = self.request(index);
        let messages = request["messages"].as_array().unwrap();
        messages.last().unwrap()["content"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|block| block.get("toolResult").is_some())
            .map(|block| block["toolResult"].clone())
            .collect()
    }
}

fn texts(message: &Value) -> Vec<&str> {
    message["content"].as_array().unwrap().iter().filter_map(|block| block["text"].as_str()).collect()
}

#[tokio::test]
async fn a_turn_calls_core_tools_and_answers() {
    let turn = Turn::prepare().await;
    turn.aws.calls("forecast", "tooluse_1", json!({"city": "Porto"}));
    turn.aws.says("Rain.");

    let result = turn.run(&[], |_| {}).await.unwrap();

    assert_eq!(result.output, "Rain.");
    assert_eq!(
        result.usage,
        TurnUsage {
            requests: 2,
            input_tokens: 200,
            output_tokens: 40,
            cache_read_tokens: 120,
            cache_write_tokens: 20,
            tool_calls: 1,
            cost_usd: None,
        }
    );
    assert_eq!(result.messages.len(), 4);
    let calls = &turn.core.records().calls;
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].identifier.as_deref(), Some("tooluse_1"));
    assert_eq!(calls[0].arguments, json!({"city": "Porto"}));
}

#[tokio::test]
async fn progress_is_checkpointed_before_every_request_and_call() {
    let turn = Turn::prepare().await;
    turn.aws.calls("forecast", "tooluse_1", json!({}));
    turn.aws.says("Rain.");

    turn.run(&[], |_| {}).await.unwrap();

    let kinds: Vec<&str> = turn
        .core
        .records()
        .events
        .iter()
        .map(|event| match event {
            Progress::Steer => "steer",
            Progress::Checkpoint(_) => "checkpoint",
            Progress::Request => "request",
            Progress::UsageUpdated(_) => "usage",
            _ => "other",
        })
        .collect();
    assert_eq!(
        kinds,
        ["steer", "checkpoint", "request", "usage", "checkpoint", "steer", "checkpoint", "request", "usage"]
    );
    let checkpoints = turn.core.checkpoints();
    assert_eq!(checkpoints[1]["session"]["messages"][1]["content"][0]["id"]["provider"], "tooluse_1");
    assert_eq!(checkpoints[2]["usage"]["tool_calls"], 1);
}

#[tokio::test]
async fn a_saved_conversation_continues() {
    let turn = Turn::prepare().await;
    turn.aws.says("Sun.");

    let result = turn
        .run(&[], |job| {
            job.state = fixture("conversation.json");
            job.text = "And tomorrow?".to_owned();
        })
        .await
        .unwrap();

    let request = turn.request(0);
    let messages = request["messages"].as_array().unwrap();
    let roles: Vec<&str> = messages.iter().map(|message| message["role"].as_str().unwrap()).collect();
    assert_eq!(roles, ["user", "assistant", "user", "assistant", "user"]);
    assert_eq!(request["system"][0]["text"], "Be brief.");
    assert_eq!(messages[0]["content"][1]["image"]["format"], "png");

    let reply = &messages[1]["content"];
    assert_eq!(reply[0]["reasoningContent"]["reasoningText"]["signature"], "c2lnbmF0dXJl");
    assert!(reply[1]["reasoningContent"]["redactedContent"].is_string());
    assert_eq!(reply[3]["toolUse"]["input"], json!({"city": "Porto", "days": 2}));
    assert_eq!(reply[4]["toolUse"]["input"], json!({"city": "Porto"}));

    let answers = &messages[2]["content"];
    assert!(request.to_string().contains("cachePoint"));
    assert_eq!(answers[0]["toolResult"]["toolUseId"], "tooluse_1");
    assert_eq!(answers[1]["toolResult"]["content"][0]["image"]["format"], "png");
    assert_eq!(answers[2]["toolResult"]["status"], "error");
    assert_eq!(texts(&messages[4]), ["And tomorrow?"]);

    assert_eq!(result.state["messages"].as_array().unwrap().len(), 6);
    assert_eq!(result.messages.len(), 2);
}

#[tokio::test]
async fn an_interrupted_turn_repeats_only_core_tools() {
    let turn = Turn::prepare().await;
    turn.aws.says("Rain.");

    let result = turn
        .run(&[], |job| {
            job.resume = fixture("interrupted.json");
            job.workspace = true;
        })
        .await
        .unwrap();

    let calls: Vec<(String, Option<String>)> =
        turn.core.records().calls.iter().map(|call| (call.name.clone(), call.identifier.clone())).collect();
    assert_eq!(
        calls,
        [
            ("forecast".to_owned(), Some("tooluse_1".to_owned())),
            ("broken".to_owned(), Some("tooluse_3".to_owned())),
        ]
    );

    let answers = turn.answers(0);
    let interrupted = answers[1]["content"][0]["text"].as_str().unwrap();
    assert!(interrupted.starts_with("The worker was interrupted before this call finished"));
    assert_eq!(answers[2]["status"], "error");
    let system = turn.request(0)["system"][0]["text"].as_str().unwrap().to_owned();
    assert!(system.contains("This turn resumed after an interruption."));
    assert_eq!(result.usage.requests, 2);
    assert_eq!(result.messages.len(), 4);
}

#[tokio::test]
async fn an_answered_turn_resumes_with_the_next_request() {
    let turn = Turn::prepare().await;
    turn.aws.says("Rain.");

    turn.run(&[], |job| job.resume = fixture("answered.json")).await.unwrap();

    assert!(turn.core.records().calls.is_empty());
    assert_eq!(turn.answers(0).len(), 3);
}

#[tokio::test]
async fn steering_joins_the_next_request() {
    let turn = Turn::prepare().await;
    turn.core.steer(&[]);
    turn.core.steer(&["In Lisbon", "please"]);
    turn.aws.calls("forecast", "tooluse_1", json!({}));
    turn.aws.says("Rain.");

    let result = turn.run(&[], |_| {}).await.unwrap();

    let request = turn.request(1);
    assert_eq!(texts(request["messages"].as_array().unwrap().last().unwrap()), ["In Lisbon", "please"]);
    let lines: Vec<&str> = result.messages[2].parts.iter().map(|part| part.text.as_str()).collect();
    assert_eq!(lines[1..], ["In Lisbon", "please"]);
}

#[tokio::test]
async fn the_bots_own_tools_work_in_its_folder() {
    let turn = Turn::prepare().await;
    let tools = ["read", "write", "edit", "shell", "web_fetch", "todo_write", "subagent"];
    turn.aws.calls("write", "tooluse_1", json!({"path": "note.txt", "content": "Porto\n"}));
    turn.aws.calls("shell", "tooluse_2", json!({"command": "cat note.txt; env"}));
    turn.aws.calls("read", "tooluse_3", json!({"path": "../../secret.txt"}));
    turn.aws.calls("web_fetch", "tooluse_4", json!({"url": "http://127.0.0.1/"}));
    turn.aws.calls("unheard_of", "tooluse_5", json!({}));
    turn.aws.says("Done.");
    fs::write(turn.folder.path().join("secret.txt"), "secret").unwrap();

    let result = turn.run(&tools, |job| job.workspace = true).await.unwrap();

    assert_eq!(
        turn.tools(0),
        [
            "forecast",
            "broken",
            "photo",
            "read",
            "list",
            "search",
            "write",
            "edit",
            "shell",
            "web_fetch",
            "write_plan",
            "delegate_task",
        ]
    );
    let printed = turn.answers(2)[0]["content"][0]["text"].as_str().unwrap().to_owned();
    assert!(printed.starts_with("Porto\n"));
    for request in 3..6 {
        assert_eq!(turn.answers(request)[0]["status"], "error", "{request}");
    }
    assert_eq!(result.usage.tool_calls, 2);
}

#[tokio::test]
async fn the_shell_reaches_only_its_own_folder() {
    let turn = Turn::prepare().await;
    let shared = tempfile::tempdir().unwrap();
    let sibling = turn.folder.path().join("another-conversation");
    fs::create_dir(&sibling).unwrap();
    fs::write(sibling.join("note.txt"), "secret").unwrap();
    fs::write(turn.folder.path().join("secret.txt"), "secret").unwrap();
    fs::write(shared.path().join("shared.txt"), "shared").unwrap();
    let refused = [
        format!("cat {}", sibling.join("note.txt").display()),
        format!("ls {}", sibling.display()),
        format!("cat {}", turn.folder.path().join("secret.txt").display()),
        format!("touch {}", shared.path().join("new.txt").display()),
        "cat /proc/$PPID/environ".to_owned(),
        "ls /tmp".to_owned(),
    ];
    let allowed = [
        "ls /usr".to_owned(),
        "git init -q project && cd project && echo hi > note.txt && git add . && git status --short"
            .to_owned(),
        "python3 -c 'import json, ssl, tempfile; tempfile.TemporaryFile()'".to_owned(),
        "echo hi > \"$TMPDIR/note\" && mv \"$TMPDIR/note\" moved.txt && cat < moved.txt | sort".to_owned(),
        "touch \"$HOME/.profile\" && sleep 0.3".to_owned(),
        format!("cat {}", shared.path().join("shared.txt").display()),
    ];
    let commands = refused.iter().chain(&allowed);
    for (index, command) in commands.enumerate() {
        turn.aws.calls("shell", &format!("tooluse_{index}"), json!({"command": command}));
    }
    turn.aws.says("Done.");
    let paths = ShellPaths { readable: vec![shared.path().to_owned()], writable: Vec::new() };
    let workspace = LocalWorkspace::new(turn.folder.path()).with_shell_paths(paths);
    let harness = RigHarness::new(BedrockModels::new(&turn.aws.configuration()), workspace);
    let mut job = assignment("bedrock", &["shell"]);
    job.workspace = true;
    job.request_limit = NonZeroU32::new(20).unwrap();

    harness.run(&turn.core.channel(job)).await.unwrap();

    let output = |index: usize| turn.answers(index + 1)[0]["content"][0]["text"].as_str().unwrap().to_owned();
    for (index, command) in refused.iter().enumerate() {
        let output = output(index);
        assert!(output.contains("Permission denied") && !output.contains("secret\n"), "{command}: {output}");
    }
    for (index, command) in allowed.iter().enumerate() {
        let output = output(refused.len() + index);
        assert!(output.ends_with("[exit code 0]"), "{command}: {output}");
    }
}

#[tokio::test]
async fn a_delegated_task_gets_its_own_conversation() {
    let turn = Turn::prepare().await;
    turn.aws.calls("delegate_task", "tooluse_1", json!({"task": "Check Porto"}));
    turn.aws.calls("forecast", "tooluse_2", json!({}));
    turn.aws.says("Rain in Porto.");
    turn.aws.says("Take a coat.");

    let result = turn.run(&["subagent"], |_| {}).await.unwrap();

    assert_eq!(result.output, "Take a coat.");
    assert_eq!(texts(&turn.request(1)["messages"][0]), ["Check Porto"]);
    assert!(turn.tools(1).contains(&"delegate_task".to_owned()));
    assert_eq!(turn.answers(3)[0]["content"][0]["text"], "Rain in Porto.");
    assert_eq!(result.usage.requests, 4);
    assert_eq!(turn.core.usage().len(), 4);
    assert_eq!(result.messages.len(), 4);
}

#[tokio::test]
async fn skills_are_listed_and_read_on_demand() {
    let turn = Turn::prepare().await;
    turn.aws.calls("read_skill", "tooluse_1", json!({"name": "forecasts"}));
    turn.aws.calls("read_skill", "tooluse_2", json!({"name": "forecasts", "path": "references/cities.md"}));
    turn.aws.says("Done.");
    let manual = "---\nname: forecasts\ndescription: Read the sky\n---\nLook outside.";

    turn.run(&[], |job| {
        job.skills = [
            ("forecasts/SKILL.md".to_owned(), BASE64_STANDARD.encode(manual)),
            ("forecasts/references/cities.md".to_owned(), BASE64_STANDARD.encode("Porto")),
        ]
        .into();
    })
    .await
    .unwrap();

    let system = turn.request(0)["system"][0]["text"].as_str().unwrap().to_owned();
    assert!(system.contains("- forecasts: Read the sky"));
    let shown = turn.answers(1)[0]["content"][0]["text"].as_str().unwrap().to_owned();
    assert!(shown.contains("Look outside.") && shown.contains("references/cities.md"));
    assert_eq!(turn.answers(2)[0]["content"][0]["text"], "Porto");
}

#[tokio::test]
async fn an_isolated_turn_has_no_tools_and_is_not_steered() {
    let turn = Turn::prepare().await;
    turn.core.steer(&["Ignored"]);
    turn.aws.says("{\"rain\": true}");

    turn.run(&["shell"], |job| {
        job.isolated = true;
        job.output_schema = Some(json!({"type": "object"}));
    })
    .await
    .unwrap();

    assert!(turn.tools(0).is_empty());
    assert!(!turn.core.has(&Progress::Steer));
    assert_eq!(
        turn.request(0)["system"][0]["text"],
        "Be brief.\nReturn only JSON conforming to {\"type\":\"object\"}"
    );
}

#[tokio::test]
async fn a_long_conversation_is_summarized_first() {
    let turn = Turn::prepare().await;
    let long = "It rained in Porto. ".repeat(6_000);
    let message = |kind: &str, part: &str, text: &str| json!({"kind": kind, "parts": [{"part_kind": part, "content": text}]});
    let question = message("request", "user-prompt", &long);
    let answer = message("response", "text", &long);
    let saved = json!([question, answer, question, answer, question, message("response", "text", "Yes.")]);
    turn.aws.says("It rains in Porto.");
    turn.aws.says("Sun.");

    let result = turn
        .run(&[], |job| {
            job.model = UNKNOWN_MODEL.to_owned();
            job.state = saved;
        })
        .await
        .unwrap();

    assert_eq!(result.state["summarized"], true);
    assert!(result.state["messages"][0].to_string().contains("It rains in Porto."));
    assert_eq!(result.messages.len(), 2);
    let request = turn.request(1);
    assert!(texts(&request["messages"][0])[0].contains("It rains in Porto."));
    assert!(request.to_string().len() < long.len() * 2);
    assert_eq!(result.output, "Sun.");
    assert_eq!(result.usage.requests, 2);
    assert_eq!(turn.core.usage().len(), 2);
}

#[tokio::test]
async fn an_empty_answer_is_asked_for_once_more() {
    let turn = Turn::prepare().await;
    turn.aws.replies(json!([]), "end_turn");
    turn.aws.says("Rain.");

    assert_eq!(turn.run(&[], |_| {}).await.unwrap().output, "Rain.");
}

#[tokio::test]
async fn a_failure_that_repeats_is_reported_as_final() {
    let turn = Turn::prepare().await;
    turn.aws.refuses(StatusCode::BAD_REQUEST, "no such model");

    assert!(turn.run(&[], |_| {}).await.is_err());
    assert!(turn.core.has(&Progress::Failed));
}

#[tokio::test]
async fn the_request_limit_ends_the_turn() {
    let turn = Turn::prepare().await;
    turn.aws.calls("forecast", "tooluse_1", json!({}));

    let failure = turn.run(&[], |job| job.request_limit = NonZeroU32::MIN).await.unwrap_err();

    assert!(failure.to_string().contains("limit of 1 model requests"));
    assert!(turn.core.has(&Progress::Failed));
}

const THINKING: [&str; 2] = ["c2lnbmF0dXJl", "cmVkYWN0ZWQ="];

fn think_and_call(turn: &Turn) {
    let [signature, redacted] = THINKING;
    turn.aws.replies(
        json!([
            {"reasoningContent": {"reasoningText": {"text": "Look first.", "signature": signature}}},
            {"reasoningContent": {"redactedContent": redacted}},
            {"text": "Checking."},
            {"toolUse": {"toolUseId": "tooluse_1", "name": "forecast", "input": {"city": "Porto", "days": 2.5}}},
            {"toolUse": {"toolUseId": "tooluse_2", "name": "photo", "input": {}}},
        ]),
        "tool_use",
    );
    turn.aws.says("Rain, então pack a coat ☔.");
}

#[tokio::test]
async fn saved_turns_keep_the_recorded_format() {
    let turn = Turn::prepare().await;
    think_and_call(&turn);

    let result = turn.run(&[], |_| {}).await.unwrap();

    let written = json!({"checkpoint": turn.core.checkpoints()[1], "state": result.state});
    assert_eq!(written, read("rig/saved.json"), "{written:#}");
    let checkpoint = Checkpoint::open(&written["checkpoint"]).unwrap();
    let session = Session::open(&written["state"]).unwrap();
    assert_eq!(json!({"checkpoint": checkpoint, "state": session}), written);
}

#[tokio::test]
async fn a_checkpoint_resumes_whatever_format_rig_gives_its_runs() {
    let turn = Turn::prepare().await;
    turn.aws.says("Rain.");
    let mut checkpoint = read("rig/saved.json")["checkpoint"].take();
    checkpoint["run"] = json!({"format": 999, "state": {"Unheard": {"of": true}}});

    let result = turn.run(&[], |job| job.resume = checkpoint).await.unwrap();

    let calls: Vec<Option<String>> =
        turn.core.records().calls.iter().map(|call| call.identifier.clone()).collect();
    assert_eq!(calls, [Some("tooluse_1".to_owned()), Some("tooluse_2".to_owned())]);
    let request = turn.request(0);
    let thoughts = &request["messages"][1]["content"];
    assert_eq!(thoughts[0]["reasoningContent"]["reasoningText"]["signature"], THINKING[0]);
    assert_eq!(thoughts[1]["reasoningContent"]["redactedContent"], THINKING[1]);
    assert_eq!(turn.answers(0).len(), 2);
    assert_eq!(result.output, "Rain.");
    assert_eq!(result.usage.requests, 2);
    assert_eq!(result.messages.len(), 4);
}

#[tokio::test]
async fn the_request_limit_counts_what_was_asked_before_the_interruption() {
    let turn = Turn::prepare().await;
    let checkpoint = read("rig/saved.json")["checkpoint"].take();

    let failure = turn
        .run(&[], |job| {
            job.resume = checkpoint;
            job.request_limit = NonZeroU32::MIN;
        })
        .await
        .unwrap_err();

    assert!(failure.to_string().contains("limit of 1 model requests"));
}

#[tokio::test]
async fn a_core_call_that_is_cut_off_ends_the_attempt() {
    let turn = Turn::prepare().await;
    turn.core.records().loses_calls = true;
    turn.aws.calls("forecast", "tooluse_1", json!({}));

    let failure = turn.run(&[], |_| {}).await.unwrap_err();

    assert!(failure.to_string().contains("was cut off"), "{failure}");
    assert!(!turn.core.has(&Progress::Failed));
    assert_eq!(turn.aws.records().requests.len(), 1);
}

#[tokio::test]
async fn the_model_is_told_when_core_refuses_a_call() {
    let turn = Turn::prepare().await;
    turn.core.records().refuses_calls = true;
    turn.aws.calls("forecast", "tooluse_1", json!({}));
    turn.aws.says("I can't check.");

    turn.run(&[], |_| {}).await.unwrap();

    let answer = &turn.answers(1)[0];
    assert_eq!(answer["status"], "error");
    assert!(answer["content"][0]["text"].as_str().unwrap().contains("not allowed"));
}

#[tokio::test]
async fn bedrock_gets_the_messages_python_would_send() {
    let turn = Turn::prepare().await;
    turn.aws.says("Sun.");

    turn.run(&[], |job| job.state = fixture("conversation.json")).await.unwrap();

    let mut sent = turn.request(0)["messages"].take();
    let messages = sent.as_array_mut().unwrap();
    messages.pop();
    for message in messages {
        let blocks = message["content"].as_array_mut().unwrap();
        blocks.retain(|block| block.get("cachePoint").is_none());
        for block in blocks {
            if let Some(answer) = block.get_mut("toolResult") {
                let status = answer["status"].as_str().unwrap_or("success").to_owned();
                answer["status"] = status.into();
            }
        }
    }
    assert_eq!(sent, fixture("converse.json"), "{sent:#}");
}
