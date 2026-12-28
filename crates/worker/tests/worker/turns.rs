use std::fs;
use std::num::NonZeroU32;
use std::sync::Arc;

use base64::prelude::{BASE64_STANDARD, Engine};
use serde::Deserialize;
use serde_json::{Value, json};
use tanuki_protocol::{Assignment, ComputerReadiness, HarnessResult, Progress, TurnUsage};
use tanuki_provider::{AssistantContent, Checkpoint, ModelError, Session};
use tanuki_worker::Result;
use tanuki_worker::harness::{AgentHarness, Harness};

use crate::fake_core::FakeCore;
use crate::fake_provider::FakeProvider;
use crate::fakes::{assignment, fixture};

struct Turn {
    core: FakeCore,
    provider: FakeProvider,
}

impl Turn {
    async fn prepare() -> Self {
        Self { core: FakeCore::start().await, provider: FakeProvider::default() }
    }

    async fn run(&self, tools: &[&str], change: impl FnOnce(&mut Assignment)) -> Result<HarnessResult> {
        let mut job = assignment("example", tools);
        change(&mut job);
        let harness = AgentHarness::new(Arc::new(self.provider.clone()));

        harness.run(&self.core.channel(job)).await
    }

    fn request(&self, index: usize) -> Value {
        self.provider.requests()[index].clone()
    }

    fn tools(&self, index: usize) -> Vec<String> {
        let request = self.request(index);
        request["tools"].as_array().unwrap().iter().map(|tool| tool.as_str().unwrap().to_owned()).collect()
    }

    fn answers(&self, index: usize) -> Vec<Value> {
        let request = self.request(index);
        let messages = request["messages"].as_array().unwrap();
        messages.last().unwrap()["content"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|block| block["type"] == "toolresult")
            .cloned()
            .collect()
    }
}

fn texts(message: &Value) -> Vec<&str> {
    message["content"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|block| block["type"] == "text")
        .filter_map(|block| block["text"].as_str())
        .collect()
}

#[tokio::test]
async fn a_turn_calls_core_tools_and_answers() {
    let turn = Turn::prepare().await;
    turn.provider.calls("forecast", "tooluse_1", json!({"city": "Porto"}));
    turn.provider.says("Rain.");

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
    turn.provider.calls("forecast", "tooluse_1", json!({}));
    turn.provider.says("Rain.");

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
    assert_eq!(checkpoints[1]["session"]["messages"][1]["content"][0]["id"], "tooluse_1");
    assert_eq!(checkpoints[2]["usage"]["tool_calls"], 1);
}

#[tokio::test]
async fn a_saved_conversation_continues() {
    let turn = Turn::prepare().await;
    turn.provider.says("Sun.");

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
    assert_eq!(request["system"], "Be brief.");
    assert_eq!(messages[0]["content"][1]["media_type"], "png");

    let answers = &messages[2]["content"];
    assert_eq!(answers[0]["call"], "tooluse_1");
    assert_eq!(answers[1]["content"][0]["media_type"], "png");
    assert_eq!(answers[2]["is_error"], true);
    assert_eq!(texts(&messages[4]), ["And tomorrow?"]);

    assert_eq!(result.state["messages"].as_array().unwrap().len(), 6);
    assert_eq!(result.messages.len(), 2);
}

#[tokio::test]
async fn an_interrupted_turn_repeats_only_core_tools() {
    let turn = Turn::prepare().await;
    turn.provider.says("Rain.");

    let result = turn
        .run(&[], |job| {
            job.resume = fixture("interrupted.json");
            job.computer = true;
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
    assert_eq!(answers[2]["is_error"], true);
    let system = turn.request(0)["system"].as_str().unwrap().to_owned();
    assert!(system.contains("This turn resumed after an interruption."));
    assert_eq!(result.usage.requests, 2);
    assert_eq!(result.messages.len(), 4);
}

#[tokio::test]
async fn an_answered_turn_resumes_with_the_next_request() {
    let turn = Turn::prepare().await;
    turn.provider.says("Rain.");

    turn.run(&[], |job| job.resume = fixture("answered.json")).await.unwrap();

    assert!(turn.core.records().calls.is_empty());
    assert_eq!(turn.answers(0).len(), 3);
}

#[tokio::test]
async fn steering_joins_the_next_request() {
    let turn = Turn::prepare().await;
    turn.core.steer(&[]);
    turn.core.steer(&["In Lisbon", "please"]);
    turn.provider.calls("forecast", "tooluse_1", json!({}));
    turn.provider.says("Rain.");

    let result = turn.run(&[], |_| {}).await.unwrap();

    let request = turn.request(1);
    assert_eq!(texts(request["messages"].as_array().unwrap().last().unwrap()), ["In Lisbon", "please"]);
    let lines: Vec<&str> = result.messages[2].parts.iter().map(|part| part.text.as_str()).collect();
    assert_eq!(lines[1..], ["In Lisbon", "please"]);
}

#[tokio::test]
async fn the_bots_own_tools_work_on_its_computer() {
    let turn = Turn::prepare().await;
    let tools = ["read", "write", "edit", "shell", "web_fetch", "todo_write", "subagent"];
    turn.provider.calls("write", "tooluse_1", json!({"path": "note.txt", "content": "Porto\n"}));
    turn.provider.calls("shell", "tooluse_2", json!({"command": "cat note.txt; env"}));
    turn.provider.calls("read", "tooluse_3", json!({"path": "missing.txt"}));
    turn.provider.calls("web_fetch", "tooluse_4", json!({"url": "http://127.0.0.1/"}));
    turn.provider.calls("unheard_of", "tooluse_5", json!({}));
    turn.provider.says("Done.");
    turn.core.records().naps.extend([ComputerReadiness::Starting, ComputerReadiness::Ready]);
    turn.core.records().asleep = true;

    let result = turn.run(&tools, |job| job.computer = true).await.unwrap();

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
    assert!(printed.starts_with("Porto\n") && printed.ends_with("[exit code 0]"));
    assert_eq!(fs::read(turn.core.computer.home().join("note.txt")).unwrap(), b"Porto\n");
    for request in 3..6 {
        assert_eq!(turn.answers(request)[0]["is_error"], true, "{request}");
    }
    assert_eq!(result.usage.tool_calls, 2);
}

#[tokio::test]
async fn commands_have_a_limit_run_in_the_background_and_keep_long_output() {
    let turn = Turn::prepare().await;
    let commands = [
        json!({"command": "echo before; sleep 30", "timeout_seconds": 1}),
        json!({"command": "sleep 30; echo done", "background": true}),
        json!({"command": "seq 1 20000"}),
        json!({"command": "exit 3"}),
    ];
    for (index, command) in commands.iter().enumerate() {
        turn.provider.calls("shell", &format!("tooluse_{index}"), command.clone());
    }
    turn.provider.says("Done.");

    turn.run(&["shell"], |job| job.computer = true).await.unwrap();

    let output = |index: usize| turn.answers(index + 1)[0]["content"][0]["text"].as_str().unwrap().to_owned();
    assert!(output(0).starts_with("before\n[stopped after 1 seconds"));
    let group = output(1).split("kill -- -").nth(1).unwrap().trim_end_matches("`.").to_owned();
    assert!(
        std::process::Command::new("kill").args(["--", &format!("-{group}")]).status().unwrap().success()
    );
    let long = output(2);
    assert!(long.starts_with("1\n2\n") && long.ends_with("20000\n[exit code 0]") && long.len() < 31_000);
    let log = long.split("the full output is in ").nth(1).unwrap().split(']').next().unwrap();
    assert!(fs::read_to_string(log).unwrap().contains("\n10000\n"));
    assert_eq!(output(3), "[exit code 3]");
}

#[tokio::test]
async fn the_model_hears_why_the_computer_cannot_be_used() {
    let turn = Turn::prepare().await;
    turn.provider.calls("shell", "tooluse_1", json!({"command": "ls"}));
    turn.provider.says("I can't.");
    turn.core.records().asleep = true;
    turn.core.records().naps.push_back(ComputerReadiness::Refused { reason: "it needs a VM".to_owned() });

    turn.run(&["shell"], |job| job.computer = true).await.unwrap();

    let answer = &turn.answers(1)[0];
    assert_eq!(answer["is_error"], true);
    assert!(answer["content"][0]["text"].as_str().unwrap().contains("it needs a VM"));
}

#[tokio::test]
async fn a_delegated_task_gets_its_own_conversation() {
    let turn = Turn::prepare().await;
    turn.provider.calls("delegate_task", "tooluse_1", json!({"task": "Check Porto"}));
    turn.provider.calls("forecast", "tooluse_2", json!({}));
    turn.provider.says("Rain in Porto.");
    turn.provider.says("Take a coat.");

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
    turn.provider.calls("read_skill", "tooluse_1", json!({"name": "forecasts"}));
    turn.provider.calls(
        "read_skill",
        "tooluse_2",
        json!({"name": "forecasts", "path": "references/cities.md"}),
    );
    turn.provider.says("Done.");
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

    let system = turn.request(0)["system"].as_str().unwrap().to_owned();
    assert!(system.contains("- forecasts: Read the sky"));
    let shown = turn.answers(1)[0]["content"][0]["text"].as_str().unwrap().to_owned();
    assert!(shown.contains("Look outside.") && shown.contains("references/cities.md"));
    assert_eq!(turn.answers(2)[0]["content"][0]["text"], "Porto");
}

#[tokio::test]
async fn an_isolated_turn_has_no_tools_and_is_not_steered() {
    let turn = Turn::prepare().await;
    turn.core.steer(&["Ignored"]);
    turn.provider.says("{\"rain\": true}");

    turn.run(&["shell"], |job| {
        job.isolated = true;
        job.output_schema = Some(json!({"type": "object"}));
    })
    .await
    .unwrap();

    assert!(turn.tools(0).is_empty());
    assert!(!turn.core.has(&Progress::Steer));
    assert_eq!(turn.request(0)["system"], "Be brief.\nReturn only JSON conforming to {\"type\":\"object\"}");
}

#[tokio::test]
async fn a_long_conversation_is_summarized_first() {
    let turn = Turn::prepare().await;
    let long = "It rained in Porto. ".repeat(6_000);
    let message = |role: &str, text: &str| json!({"role": role, "content": [{"type": "text", "text": text}]});
    let [question, answer] = ["user", "assistant"].map(|role| message(role, &long));
    let last = message("assistant", "Yes.");
    let saved = json!({"messages": [question, answer, question, answer, question, last]});
    turn.provider.says("It rains in Porto.");
    turn.provider.says("Sun.");

    let result = turn
        .run(&[], |job| {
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
    turn.provider.replies([]);
    turn.provider.says("Rain.");

    assert_eq!(turn.run(&[], |_| {}).await.unwrap().output, "Rain.");
}

#[tokio::test]
async fn a_failure_that_repeats_is_reported_as_final() {
    let turn = Turn::prepare().await;
    turn.provider.fails(ModelError::Rejected("no such model".to_owned()));

    assert!(turn.run(&[], |_| {}).await.is_err());
    assert!(turn.core.has(&Progress::Failed { reason: None }));
}

#[tokio::test]
async fn the_request_limit_ends_the_turn() {
    let turn = Turn::prepare().await;
    turn.provider.calls("forecast", "tooluse_1", json!({}));

    let failure = turn.run(&[], |job| job.request_limit = NonZeroU32::MIN).await.unwrap_err();

    assert!(failure.to_string().contains("limit of 1 model requests"));
    assert!(turn.core.has(&Progress::Failed { reason: None }));
}

fn think_and_call(turn: &Turn) {
    turn.provider.replies([
        AssistantContent::Reasoning { text: "Look first.".to_owned(), redacted: false, vendor: None },
        AssistantContent::text("Checking."),
        AssistantContent::tool_call("tooluse_1", "forecast", json!({"city": "Porto", "days": 2.5})),
        AssistantContent::tool_call("tooluse_2", "photo", json!({})),
    ]);
    turn.provider.says("Rain, então pack a coat ☔.");
}

#[tokio::test]
async fn saved_turns_keep_the_recorded_format() {
    let turn = Turn::prepare().await;
    think_and_call(&turn);

    let result = turn.run(&[], |_| {}).await.unwrap();

    let written = json!({"checkpoint": turn.core.checkpoints()[1], "state": result.state});
    assert_eq!(written, fixture("versioned.json"), "{written:#}");
    let checkpoint = Checkpoint::deserialize(&written["checkpoint"]).unwrap();
    let session = Session::deserialize(&written["state"]).unwrap();
    assert_eq!(json!({"checkpoint": checkpoint, "state": session}), written);
}

#[tokio::test]
async fn a_checkpoint_of_an_earlier_release_resumes() {
    let turn = Turn::prepare().await;
    turn.provider.says("Rain.");
    let mut checkpoint = fixture("saved.json")["checkpoint"].take();
    checkpoint["run"] = json!({"format": 999, "state": {"Unheard": {"of": true}}});

    let result = turn.run(&[], |job| job.resume = checkpoint).await.unwrap();

    let calls: Vec<Option<String>> =
        turn.core.records().calls.iter().map(|call| call.identifier.clone()).collect();
    assert_eq!(calls, [Some("tooluse_1".to_owned()), Some("tooluse_2".to_owned())]);
    assert_eq!(turn.answers(0).len(), 2);
    assert_eq!(result.output, "Rain.");
    assert_eq!(result.usage.requests, 2);
    assert_eq!(result.messages.len(), 4);
}

#[tokio::test]
async fn the_request_limit_counts_what_was_asked_before_the_interruption() {
    let turn = Turn::prepare().await;
    let checkpoint = fixture("saved.json")["checkpoint"].take();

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
    turn.provider.calls("forecast", "tooluse_1", json!({}));

    let failure = turn.run(&[], |_| {}).await.unwrap_err();

    assert!(failure.to_string().contains("was cut off"), "{failure}");
    assert!(!turn.core.has(&Progress::Failed { reason: None }));
    assert_eq!(turn.provider.requests().len(), 1);
}

#[tokio::test]
async fn the_model_is_told_when_core_refuses_a_call() {
    let turn = Turn::prepare().await;
    turn.core.records().refuses_calls = true;
    turn.provider.calls("forecast", "tooluse_1", json!({}));
    turn.provider.says("I can't check.");

    turn.run(&[], |_| {}).await.unwrap();

    let answer = &turn.answers(1)[0];
    assert_eq!(answer["is_error"], true);
    assert!(answer["content"][0]["text"].as_str().unwrap().contains("not allowed"));
}

#[tokio::test]
async fn several_calls_are_answered_in_order_and_together() {
    let turn = Turn::prepare().await;
    think_and_call(&turn);

    let result = turn.run(&[], |_| {}).await.unwrap();

    let called: Vec<String> = turn.core.records().calls.iter().map(|call| call.name.clone()).collect();
    assert_eq!(called, ["forecast", "photo"]);
    let answers = turn.answers(1);
    assert_eq!([&answers[0]["call"], &answers[1]["call"]], ["tooluse_1", "tooluse_2"]);
    assert_eq!(result.usage.tool_calls, 2);
}

#[tokio::test]
async fn a_call_with_malformed_arguments_is_explained_and_not_made() {
    let turn = Turn::prepare().await;
    let text = format!("{{\"city\": {}", "é".repeat(300));
    turn.provider.replies([
        AssistantContent::tool_call("tooluse_1", "forecast", text.into()),
        AssistantContent::tool_call("tooluse_2", "forecast", json!({"city": "Porto"})),
    ]);
    turn.provider.says("Rain.");

    let result = turn.run(&[], |_| {}).await.unwrap();

    let answers = turn.answers(1);
    let told = answers[0]["content"][0]["text"].as_str().unwrap();
    assert!(told.starts_with("The arguments for tool `forecast` are not a JSON object: {\"city\": éé"));
    assert!(told.contains("é… (109 more characters). Call the tool again"), "{told}");
    assert_eq!(answers[0]["is_error"], true);
    assert_eq!(turn.core.records().calls.len(), 1);
    assert_eq!(result.usage.tool_calls, 1);
    assert!(result.messages[1].parts[0].text.contains("INVALID_JSON"));
}

#[tokio::test]
async fn a_turn_the_provider_dropped_goes_on_from_its_last_checkpoint() {
    let turn = Turn::prepare().await;
    turn.provider.calls("forecast", "tooluse_1", json!({}));
    turn.provider.fails(ModelError::Unavailable("overloaded".to_owned()));

    assert!(turn.run(&[], |_| {}).await.is_err());
    assert!(!turn.core.has(&Progress::Failed { reason: None }));
    let checkpoint = turn.core.checkpoints().last().unwrap().clone();

    let resumed = Turn::prepare().await;
    resumed.provider.says("Rain.");
    let result = resumed.run(&[], |job| job.resume = checkpoint).await.unwrap();

    assert_eq!(result.output, "Rain.");
    assert!(resumed.core.records().calls.is_empty());
    assert_eq!(resumed.request(0)["messages"], turn.request(1)["messages"]);
    assert_eq!(result.usage.requests, 2);
}

#[tokio::test]
async fn an_empty_answer_leaves_nothing_behind_and_a_second_one_ends_the_attempt() {
    let turn = Turn::prepare().await;
    turn.provider.replies([AssistantContent::text(" ")]);
    turn.provider.replies([]);

    let failure = turn.run(&[], |_| {}).await.unwrap_err();

    let messages = turn.request(1)["messages"].as_array().unwrap().clone();
    assert_eq!(messages.len(), 2);
    assert_eq!(texts(&messages[1]), ["Your last message was empty. Answer now, or call a tool."]);
    assert!(failure.to_string().contains("no answer"), "{failure}");
}

#[tokio::test]
async fn a_conversation_that_cannot_be_shortened_is_refused() {
    let turn = Turn::prepare().await;
    turn.provider.fails(ModelError::Overflow("prompt is too long".to_owned()));
    turn.provider.replies([AssistantContent::text("")]);

    let failure = turn.run(&[], |job| job.state = fixture("long.json")).await.unwrap_err();

    assert!(failure.to_string().contains("too long for the model"), "{failure}");
}

#[tokio::test]
async fn a_conversation_of_a_newer_release_is_left_alone() {
    let turn = Turn::prepare().await;

    let failure = turn
        .run(&[], |job| job.state = json!({"version": 2, "messages": [], "summarized": false}))
        .await
        .unwrap_err();

    assert!(failure.to_string().contains("saved in format 2"), "{failure}");
    assert!(!turn.core.has(&Progress::Failed { reason: None }));
    assert!(turn.provider.requests().is_empty());
}
