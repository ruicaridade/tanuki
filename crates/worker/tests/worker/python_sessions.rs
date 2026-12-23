use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use tanuki_protocol::HarnessMessage;
use tanuki_worker::harnesses::rig::{Checkpoint, Session, transcript};

pub fn fixture(name: &str) -> Value {
    read(&format!("python/{name}"))
}

pub fn read(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn lines(message: &HarnessMessage) -> Vec<(String, Option<String>)> {
    message.parts.iter().map(|part| (part.text.clone(), part.tool.clone())).collect()
}

#[test]
fn a_python_conversation_reads_as_python_told_it() {
    let session = Session::open(&fixture("conversation.json")).unwrap();
    let expected: Vec<HarnessMessage> = serde_json::from_value(fixture("transcript.json")).unwrap();

    let read = transcript(&session.messages).unwrap();

    assert!(!session.summarized);
    assert_eq!(read.len(), expected.len());
    let prompt: Vec<String> = lines(&read[0]).into_iter().map(|(text, _)| text).collect();
    assert_eq!(prompt.join("\n"), expected[0].parts[0].text);
    for (read, expected) in read.iter().zip(&expected).skip(1) {
        assert_eq!((read.role, lines(read)), (expected.role, lines(expected)));
    }
}

#[test]
fn a_python_summary_stays_a_summary() {
    let session = Session::open(&fixture("compacted.json")).unwrap();

    assert!(session.summarized);
    assert_eq!(session.messages.len(), 2);
    assert!(json!(session.messages[0]).to_string().contains("They asked about Porto."));
}

#[test]
fn an_unfinished_python_turn_keeps_its_usage_and_its_own_messages() {
    let checkpoint = Checkpoint::open(&fixture("answered.json")).unwrap();

    assert_eq!(checkpoint.earlier, 0);
    assert_eq!(checkpoint.session.messages.len(), 3);
    assert_eq!(checkpoint.usage.requests, 1);
    assert_eq!(checkpoint.usage.tool_calls, 3);

    let mut saved = fixture("answered.json");
    let mut messages = fixture("compacted.json");
    messages[1]["run_id"] = "an-earlier-run".into();
    messages.as_array_mut().unwrap().append(saved["messages"].as_array_mut().unwrap());
    saved["messages"] = messages;
    let checkpoint = Checkpoint::open(&saved).unwrap();

    assert_eq!(checkpoint.earlier, 2);
    assert!(checkpoint.session.summarized);
}

#[test]
fn parts_the_worker_does_not_know_are_left_out() {
    let session = Session::open(&json!([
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

    let read = transcript(&session.messages).unwrap();

    let texts: Vec<Vec<String>> =
        read.iter().map(|message| lines(message).into_iter().map(|(text, _)| text).collect()).collect();
    assert_eq!(
        texts,
        [
            vec!["Hi", "[attachment]", "Try again"],
            vec!["[called forecast] {\"INVALID_JSON\":\"{\\\"city\\\": \"}"]
        ]
    );
}
