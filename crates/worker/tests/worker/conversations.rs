use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use tanuki_protocol::HarnessMessage;
use tanuki_worker::harnesses::pydantic_ai::Snapshot;
use tanuki_worker::harnesses::pydantic_ai::messages::{ModelMessage, transcript};

pub fn fixture(name: &str) -> Value {
    read(&format!("python/{name}"))
}

pub fn written_by_rust() -> Value {
    read("rust.json")
}

fn read(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn saved_conversations_survive_a_round_trip_unchanged() {
    for name in ["conversation.json", "compacted.json"] {
        let saved = fixture(name);
        let messages: Vec<ModelMessage> = serde_json::from_value(saved.clone()).unwrap();

        assert_eq!(json!(messages), saved, "{name}");
    }
}

#[test]
fn snapshots_survive_a_round_trip_unchanged() {
    for name in ["interrupted.json", "answered.json"] {
        let saved = fixture(name);
        let snapshot: Snapshot = serde_json::from_value(saved.clone()).unwrap();

        assert_eq!(json!(snapshot), saved, "{name}");
    }
}

#[test]
fn transcripts_match_the_ones_python_wrote() {
    let messages: Vec<ModelMessage> = serde_json::from_value(fixture("conversation.json")).unwrap();
    let expected: Vec<HarnessMessage> = serde_json::from_value(fixture("transcript.json")).unwrap();

    assert_eq!(transcript(&messages).unwrap(), expected);
}
