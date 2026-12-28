use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;

use base64::prelude::{BASE64_STANDARD, Engine};
use serde_json::{Value, json};
use tanuki_computer::tools::FileTools;
use tanuki_protocol::FileToolCall;
use uuid::Uuid;

const LONGEST_KEPT: usize = 3_000;
const SHOWN: usize = 1_000;

fn text(step: &Value, field: &str) -> String {
    step[field].as_str().unwrap().to_owned()
}

fn content(step: &Value) -> Vec<u8> {
    if let Some(encoded) = step["base64"].as_str() {
        return BASE64_STANDARD.decode(encoded).unwrap();
    }

    let pieces = step["content"].as_array().unwrap();
    let repeat = |piece: &Value| {
        let times = piece[1].as_u64().unwrap() as usize;
        piece[0].as_str().unwrap().repeat(times)
    };
    pieces.iter().map(repeat).collect::<String>().into_bytes()
}

fn shortened(value: Value, home: &str) -> Value {
    match value {
        Value::String(text) => {
            let text = text.replace(home, "{home}");
            if text.len() <= LONGEST_KEPT {
                return text.into();
            }
            let letters: Vec<char> = text.chars().collect();
            let start: String = letters[..SHOWN].iter().collect();
            let end: String = letters[letters.len() - SHOWN..].iter().collect();
            json!({"bytes": text.len(), "start": start, "end": end})
        }
        Value::Array(items) => items.into_iter().map(|item| shortened(item, home)).collect(),
        Value::Object(fields) => {
            fields.into_iter().map(|(name, value)| (name, shortened(value, home))).collect()
        }
        other => other,
    }
}

async fn take(step: &Value, home: &Path, tools: &FileTools, turn: Uuid) -> Option<Value> {
    if step.get("put").is_some() {
        let path = home.join(text(step, "put"));
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content(step)).unwrap();
    } else if step.get("link").is_some() {
        symlink(text(step, "to"), home.join(text(step, "link"))).unwrap();
    } else if step.get("mode").is_some() {
        let mode = step["bits"].as_u64().unwrap() as u32;
        fs::set_permissions(home.join(text(step, "mode")), PermissionsExt::from_mode(mode)).unwrap();
    } else if step.get("holds").is_some() {
        let held = fs::read(home.join(text(step, "holds"))).unwrap();
        return Some(shortened(String::from_utf8_lossy(&held).into(), home.to_str().unwrap()));
    } else {
        let arguments = step["arguments"].to_string().replace("{home}", home.to_str().unwrap());
        let call = FileToolCall { turn, arguments: serde_json::from_str(&arguments).unwrap() };
        let reply = tools.call(&text(step, "tool"), call).await.unwrap();
        return Some(shortened(json!(reply), home.to_str().unwrap()));
    }

    None
}

#[tokio::test]
async fn file_tools_answer_as_recorded() {
    let folder = tempfile::tempdir().unwrap();
    let home = folder.path().canonicalize().unwrap();
    let tools = FileTools::new(home.clone());
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/file_tools.json");
    let steps: Vec<Value> = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();

    for (number, step) in steps.iter().enumerate() {
        let outcome = take(step, &home, &tools, Uuid::nil()).await;
        assert_eq!(outcome.as_ref(), step.get("outcome"), "step {number}: {step}");
    }
}

#[tokio::test]
async fn a_file_with_the_longest_name_is_written_and_edited() {
    let home = tempfile::tempdir().unwrap();
    let (tools, turn, name) = (FileTools::new(home.path().to_owned()), Uuid::new_v4(), "n".repeat(255));
    let steps = [
        json!({"tool": "write", "arguments": {"path": name, "content": "one"}}),
        json!({"tool": "write", "arguments": {"path": name, "content": "two"}}),
        json!({"tool": "edit", "arguments": {
            "path": name,
            "edits": [{"old_text": "two", "new_text": "three"}],
        }}),
    ];

    for step in &steps {
        let reply = take(step, home.path(), &tools, turn).await.unwrap();
        assert_eq!(reply["status"], "success", "{reply}");
    }

    assert_eq!(fs::read_to_string(home.path().join(&name)).unwrap(), "three");
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 1);
}
