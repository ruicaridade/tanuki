use base64::prelude::{BASE64_STANDARD, Engine};
use rig_core::message::{AssistantContent, Reasoning};
use serde_json::{Map, Value, json};

use super::PROVIDER;
use crate::harnesses::pydantic_ai::messages::Thinking;

const REDACTED: &str = "redacted_content";
const REDACTED_POINTER: &str = "/reasoningContent/redactedContent";
const SIGNATURE_POINTER: &str = "/reasoningContent/reasoningText/signature";

pub fn replay(part: &Thinking) -> AssistantContent {
    let redacted = part.id.as_deref() == Some(REDACTED);
    let reasoning = AssistantContent::Reasoning(Reasoning {
        redacted,
        ..Reasoning::new(&part.content)
    });

    match &part.signature {
        Some(signature) if part.provider_name.as_deref() == Some(PROVIDER) => {
            reasoning.with_native(if redacted {
                json!({"reasoningContent": {"redactedContent": BASE64_STANDARD.encode(signature)}})
            } else {
                json!({"reasoningContent": {"reasoningText": {"text": part.content, "signature": signature}}})
            })
        }
        _ => reasoning,
    }
}

pub fn record(block: &AssistantContent, reasoning: &Reasoning) -> Option<Thinking> {
    let native = block.native_item();
    let field = |pointer: &str| native?.pointer(pointer)?.as_str();

    let (id, signature) = if reasoning.redacted {
        let content = BASE64_STANDARD.decode(field(REDACTED_POINTER)?).ok()?;
        (Some(REDACTED.to_owned()), Some(String::from_utf8(content).ok()?))
    } else {
        (None, field(SIGNATURE_POINTER).map(str::to_owned))
    };

    Some(Thinking {
        content: reasoning.text.clone(),
        id,
        signature,
        provider_name: Some(PROVIDER.to_owned()),
        rest: Map::<String, Value>::new(),
    })
}
