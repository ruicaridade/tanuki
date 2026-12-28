use std::borrow::Borrow;

use serde_json::json;
use tanuki_provider::{AssistantContent, Message, ToolContent, UserContent};

const IMAGE_CHARACTERS: u64 = 4_800;
const SAFETY_TOKENS: u64 = 4_096;
const SAFETY_PERCENT: u64 = 15;
const ROOMY_OUTPUT: u64 = 32_768;

pub fn in_request(instructions: &str, tools: &str, messages: &[impl Borrow<Message>]) -> u64 {
    let parts = messages.iter().flat_map(|message| part_lengths(message.borrow()));

    [length(instructions), length(tools)]
        .into_iter()
        .chain(parts)
        .map(|characters| (characters * 2).div_ceil(7))
        .sum()
}

pub fn in_message(message: &Message) -> u64 {
    part_lengths(message).into_iter().map(|characters| characters.div_ceil(4)).sum()
}

pub fn output_room(window: u64, input: u64) -> u64 {
    let left = window.saturating_sub(input);
    let margin = SAFETY_TOKENS.max((input * SAFETY_PERCENT).div_ceil(100));

    let room = match left.saturating_sub(margin) {
        room if room < ROOMY_OUTPUT => ROOMY_OUTPUT.min(left.saturating_sub(SAFETY_TOKENS)),
        room => room,
    };
    room.max(1)
}

fn part_lengths(message: &Message) -> Vec<u64> {
    let content = match message {
        Message::User { content } => content,
        Message::Assistant(reply) => return vec![reply.content.iter().map(reply_length).sum()],
    };

    let mut parts = Vec::new();
    let mut said = None;
    for item in content {
        match item {
            UserContent::ToolResult(result) => parts.push(result.content.iter().map(result_length).sum()),
            UserContent::Text { text } => *said.get_or_insert(0) += length(text),
            UserContent::Image(_) => *said.get_or_insert(0) += IMAGE_CHARACTERS,
        }
    }

    parts.extend(said);
    parts
}

fn reply_length(content: &AssistantContent) -> u64 {
    match content {
        AssistantContent::Text { text, .. } | AssistantContent::Reasoning { text, .. } => length(text),
        AssistantContent::ToolCall(call) => length(&call.name) + length(&json!(call.arguments).to_string()),
        AssistantContent::Opaque { .. } => 0,
    }
}

fn result_length(content: &ToolContent) -> u64 {
    match content {
        ToolContent::Text { text } => length(text),
        ToolContent::Json { value } => length(&value.to_string()),
        ToolContent::Image(_) => IMAGE_CHARACTERS,
    }
}

fn length(text: &str) -> u64 {
    text.encode_utf16().count() as u64
}
