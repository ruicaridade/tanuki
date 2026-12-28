use std::sync::Arc;

use serde_json::{Value, json};
use tanuki_protocol::Assignment;
use tanuki_provider::ModelError;
use tanuki_worker::harness::{AgentHarness, Harness};

use crate::fake_core::FakeCore;
use crate::fake_provider::FakeProvider;
use crate::fakes::{assignment, fixture};

const EVERY_TOOL: [&str; 7] = ["read", "write", "edit", "shell", "web_fetch", "todo_write", "subagent"];

async fn run(provider: &FakeProvider, tools: &[&str], change: impl FnOnce(&mut Assignment)) -> Value {
    let core = FakeCore::start().await;
    let mut job = assignment("example", tools);
    change(&mut job);

    let harness = AgentHarness::new(Arc::new(provider.clone()));
    harness.run(&core.channel(job)).await.unwrap().state
}

fn compaction(provider: &FakeProvider, state: &Value) -> Value {
    json!({
        "requests": provider.asked(),
        "summary": state["messages"][0]["content"][0]["text"],
        "kept": state["messages"].as_array().unwrap().len(),
    })
}

#[tokio::test]
async fn the_model_reads_the_recorded_tool_descriptions() {
    let provider = FakeProvider::default();
    provider.says("Rain.");

    run(&provider, &EVERY_TOOL, |job| {
        job.computer = true;
        job.skills = [("forecasts/SKILL.md".to_owned(), "TG9vayBvdXRzaWRlLg==".to_owned())].into();
    })
    .await;

    assert_eq!(provider.definitions(), fixture("tools.json"));
}

#[tokio::test]
async fn a_long_conversation_is_compacted_as_recorded() {
    let provider = FakeProvider::with_limits(8_000, 6_000);
    provider.says("They read the notes.\n\n<read-files>\nmade-up.md\n</read-files>");
    provider.says("They check the rest.");
    provider.says("Sun.");

    let state = run(&provider, &[], |job| job.state = fixture("long.json")).await;

    assert_eq!(compaction(&provider, &state), fixture("compacted.json"));
}

#[tokio::test]
async fn a_refused_conversation_is_shortened_as_recorded() {
    let provider = FakeProvider::default();
    provider.fails(ModelError::Overflow("prompt is too long: 250000 tokens".to_owned()));
    provider.says("They read the notes.");
    provider.says("They check the rest.");
    provider.says("Sun.");

    let state = run(&provider, &[], |job| {
        let mut saved = fixture("long.json");
        saved["messages"].as_array_mut().unwrap().remove(0);
        saved["summarized"] = false.into();
        job.state = saved;
    })
    .await;

    assert_eq!(compaction(&provider, &state), fixture("shortened.json"));
}
