use std::sync::Arc;

use rig_core::message::{
    AssistantContent, Message, ToolFunction, ToolResult, ToolResultContent, UserContent,
};
use serde_json::{Value, json};
use tanuki_protocol::{HarnessMessage, MessagePart, MessageRole};

const ATTACHMENT: &str = "[attachment]";
const IMAGE: &str = "[image]";

pub fn transcript(messages: &[Arc<Message>]) -> Result<Vec<HarnessMessage>, serde_json::Error> {
    messages.iter().filter_map(|message| entry(message).transpose()).collect()
}

fn entry(message: &Message) -> Result<Option<HarnessMessage>, serde_json::Error> {
    let (role, parts) = match message {
        Message::System { .. } => return Ok(None),
        Message::User { content } => (MessageRole::Request, content.iter().map(request_part).collect()),
        Message::Assistant(reply) => {
            (MessageRole::Response, reply.content.iter().filter_map(response_part).collect())
        }
    };

    Ok(Some(HarnessMessage { role, parts, raw: serde_json::to_value(message)? }))
}

fn request_part(content: &UserContent) -> MessagePart {
    match content {
        UserContent::Text(text) => MessagePart::text(&text.text),
        UserContent::ToolResult(result) => {
            let name = result.name.as_str();
            MessagePart::tool(name, format!("[{name} returned] {}", returned(result)))
        }
        UserContent::Image(_) | UserContent::Audio(_) | UserContent::Video(_) | UserContent::Document(_) => {
            MessagePart::text(ATTACHMENT)
        }
    }
}

fn response_part(content: &AssistantContent) -> Option<MessagePart> {
    match content {
        AssistantContent::Text(text) => Some(MessagePart::text(&text.text)),
        AssistantContent::ToolCall(call) => {
            let name = call.function.name.as_str();
            Some(MessagePart::tool(name, format!("[called {name}] {}", arguments(&call.function))))
        }
        _ => None,
    }
}

fn arguments(function: &ToolFunction) -> String {
    match &function.invalid_arguments {
        Some(text) => json!({"INVALID_JSON": text}).to_string(),
        None => function.arguments_json(),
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

fn data(content: &ToolResultContent) -> Option<Value> {
    match content {
        ToolResultContent::Text(text) => Some(Value::from(text.text.as_str())),
        ToolResultContent::Json { value } => Some(value.clone()),
        ToolResultContent::Image(_) => None,
    }
}
