use serde_json::{Value, json};

const CHECKED_SINCE: (u32, u32) = (5, 1);
const BINDING_BETA: &str = "thinking-binding-controls-2026-08-01";

pub fn drop_outdated_thinking(model: &str) -> Option<Value> {
    let checks_thinking = claude_version(model)? >= CHECKED_SINCE;

    checks_thinking.then(|| {
        json!({
            "anthropic_beta": [BINDING_BETA],
            "thinking": {
                "type": "adaptive",
                "block_binding": {"prefix_mismatch_behavior": "drop_block"},
            },
        })
    })
}

fn claude_version(model: &str) -> Option<(u32, u32)> {
    let (_, name) = model.split_once("anthropic.claude-")?;
    let (family, version) = name.split_once('-')?;
    if family.parse::<u32>().is_ok() {
        return None;
    }

    let mut numbers = version.split('-').map_while(|part| part.parse().ok());
    Some((numbers.next()?, numbers.next().unwrap_or(0)))
}
