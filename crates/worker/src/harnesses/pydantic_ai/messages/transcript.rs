use serde_json::{Value, json};
use tanuki_protocol::{HarnessMessage, MessagePart, MessageRole};

use super::{
    Binary, ModelMessage, RequestPart, ResponsePart, ToolReturn, UserContent, UserItem, items, plain,
};

pub fn transcript<'a>(
    messages: impl IntoIterator<Item = &'a ModelMessage>,
) -> Result<Vec<HarnessMessage>, serde_json::Error> {
    messages.into_iter().map(entry).collect()
}

fn entry(message: &ModelMessage) -> Result<HarnessMessage, serde_json::Error> {
    let (role, parts) = match message {
        ModelMessage::Request(request) => (
            MessageRole::Request,
            request.parts.iter().filter_map(request_line).collect(),
        ),
        ModelMessage::Response(response) => (
            MessageRole::Response,
            response.parts.iter().filter_map(response_line).collect(),
        ),
    };

    Ok(HarnessMessage {
        role,
        parts,
        raw: serde_json::to_value(message)?,
    })
}

fn request_line(part: &RequestPart) -> Option<MessagePart> {
    match part {
        RequestPart::UserPrompt(prompt) => Some(MessagePart::text(match &prompt.content {
            UserContent::Text(text) => text.clone(),
            UserContent::Items(items) => items.iter().map(item_line).collect::<Vec<_>>().join("\n"),
        })),
        RequestPart::ToolReturn(answer) => Some(MessagePart::tool(
            &answer.tool_name,
            format!("[{} returned] {}", answer.tool_name, returned(answer)),
        )),
        _ => None,
    }
}

fn response_line(part: &ResponsePart) -> Option<MessagePart> {
    match part {
        ResponsePart::Text(text) => Some(MessagePart::text(&text.content)),
        ResponsePart::ToolCall(call) => Some(MessagePart::tool(
            &call.tool_name,
            format!("[called {}] {}", call.tool_name, call.arguments_text()),
        )),
        _ => None,
    }
}

fn item_line(item: &UserItem) -> &str {
    match item {
        UserItem::Text(text) => text,
        UserItem::Binary(_) | UserItem::Other(_) => "[attachment]",
    }
}

fn returned(answer: &ToolReturn) -> String {
    if Binary::parse(&answer.content).is_some() {
        return "[image]".to_owned();
    }

    let all = items(&answer.content);
    let data: Vec<&Value> = all.iter().filter(|item| Binary::parse(item).is_none()).collect();
    let text = match data.as_slice() {
        [] | [Value::Null] => String::new(),
        [single] if !answer.content.is_array() || data.len() < all.len() => plain(single),
        several => json!(several).to_string(),
    };

    if answer.outcome.is_error() {
        json!({"error": text}).to_string()
    } else {
        text
    }
}
