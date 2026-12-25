use std::fs;
use std::path::Path;

use aws_config::SdkConfig;
use serde_json::{Value, json};
use tanuki_bedrock::Bedrock;
use tanuki_provider::Provider;

pub fn fixture(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/python").join(name);
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn bedrock() -> Bedrock {
    Bedrock::new(&SdkConfig::builder().build())
}

#[test]
fn a_python_summary_stays_a_summary() {
    let session = bedrock().open_session(&fixture("compacted.json")).unwrap();

    assert!(session.summarized);
    assert_eq!(session.messages.len(), 2);
    assert!(json!(session.messages[0]).to_string().contains("They asked about Porto."));
}

#[test]
fn an_unfinished_python_turn_keeps_its_usage_and_its_own_messages() {
    let checkpoint = bedrock().open_checkpoint(&fixture("answered.json")).unwrap();

    assert_eq!(checkpoint.earlier, 0);
    assert_eq!(checkpoint.session.messages.len(), 3);
    assert_eq!(checkpoint.usage.requests, 1);
    assert_eq!(checkpoint.usage.tool_calls, 3);

    let mut saved = fixture("answered.json");
    let mut messages = fixture("compacted.json");
    messages[1]["run_id"] = "an-earlier-run".into();
    messages.as_array_mut().unwrap().append(saved["messages"].as_array_mut().unwrap());
    saved["messages"] = messages;
    let checkpoint = bedrock().open_checkpoint(&saved).unwrap();

    assert_eq!(checkpoint.earlier, 2);
    assert!(checkpoint.session.summarized);
}

#[test]
fn parts_the_provider_does_not_know_are_left_out() {
    let session = bedrock()
        .open_session(&json!([
            {"kind": "request", "parts": [{"part_kind": "system-prompt", "content": "Old"}]},
            {"kind": "request", "parts": [
                {"part_kind": "user-prompt", "content": ["Hi", {"kind": "document-url", "url": "x"}]},
                {"part_kind": "retry-prompt", "content": "Try again"},
            ]},
            {"kind": "response", "parts": [
                {"part_kind": "file", "content": {}},
                {"part_kind": "tool-call", "tool_name": "forecast", "tool_call_id": "1", "args": "{\"city\": "},
            ]},
        ]))
        .unwrap();

    let messages = json!(session.messages);
    let texts: Vec<_> = messages[0]["content"]
        .as_array()
        .unwrap()
        .iter()
        .map(|block| block["text"].as_str().unwrap())
        .collect();

    assert_eq!(session.messages.len(), 2);
    assert_eq!(texts, ["Hi", "[attachment]", "Try again"]);
    assert_eq!(messages[1]["content"].as_array().unwrap().len(), 1);
    assert!(messages[1].to_string().contains("invalid_arguments"));
}
