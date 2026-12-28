use std::sync::Arc;

use serde_json::{Value, json};
use tanuki_protocol::{HarnessMessage, MessagePart, MessageRole};
use tanuki_provider::{AssistantContent, Message, ToolCall, ToolContent, ToolResult, UserContent};

const ATTACHMENT: &str = "[attachment]";
const IMAGE: &str = "[image]";

pub fn transcript(messages: &[Arc<Message>]) -> Result<Vec<HarnessMessage>, serde_json::Error> {
    messages.iter().map(|message| entry(message)).collect()
}

fn entry(message: &Message) -> Result<HarnessMessage, serde_json::Error> {
    let (role, parts) = match message {
        Message::User { content } => (MessageRole::Request, content.iter().map(request_part).collect()),
        Message::Assistant(reply) => {
            (MessageRole::Response, reply.content.iter().filter_map(response_part).collect())
        }
    };

    Ok(HarnessMessage { role, parts, raw: serde_json::to_value(message)? })
}

fn request_part(content: &UserContent) -> MessagePart {
    match content {
        UserContent::Text { text } => MessagePart::text(text),
        UserContent::ToolResult(result) => {
            let name = &result.name;
            MessagePart::tool(name, format!("[{name} returned] {}", returned(result)))
        }
        UserContent::Image(_) => MessagePart::text(ATTACHMENT),
    }
}

fn response_part(content: &AssistantContent) -> Option<MessagePart> {
    match content {
        AssistantContent::Text { text, .. } => Some(MessagePart::text(text)),
        AssistantContent::ToolCall(call) => {
            let name = &call.name;
            Some(MessagePart::tool(name, format!("[called {name}] {}", arguments(call))))
        }
        AssistantContent::Reasoning { .. } | AssistantContent::Opaque { .. } => None,
    }
}

fn arguments(call: &ToolCall) -> String {
    match &call.invalid_arguments {
        Some(text) => json!({"INVALID_JSON": text}).to_string(),
        None => json!(call.arguments).to_string(),
    }
}

fn returned(result: &ToolResult) -> String {
    let data: Vec<Value> = result.content.iter().filter_map(data).collect();
    let text = match data.as_slice() {
        [] if result.content.is_empty() => String::new(),
        [] => IMAGE.to_owned(),
        [Value::String(text)] => text.clone(),
        [single] => single.to_string(),
        several => json!(several).to_string(),
    };

    if result.is_error { json!({"error": text}).to_string() } else { text }
}

fn data(content: &ToolContent) -> Option<Value> {
    match content {
        ToolContent::Text { text } => Some(Value::from(text.as_str())),
        ToolContent::Json { value } => Some(value.clone()),
        ToolContent::Image(_) => None,
    }
}
