use std::sync::Arc;

use serde_json::Value;
use tanuki_provider::{AssistantContent, Message, Summary, ToolContent, ToolResult, UserContent};

pub const SYSTEM: &str = include_str!("prompts/system.md").trim_ascii_end();
pub const NO_HISTORY: &str = "No prior history.";

const FIRST: &str = include_str!("prompts/first.md").trim_ascii_end();
const UPDATE: &str = include_str!("prompts/update.md").trim_ascii_end();
const LATEST_TURN: &str = include_str!("prompts/latest_turn.md").trim_ascii_end();
const LONGEST_RESULT: usize = 2_000;

pub fn history(messages: &[Arc<Message>], previous: Option<&str>) -> String {
    let conversation = format!("<conversation>\n{}\n</conversation>\n\n", written(messages));

    match previous {
        Some(previous) => {
            format!("{conversation}<previous-summary>\n{previous}\n</previous-summary>\n\n{UPDATE}")
        }
        None => conversation + FIRST,
    }
}

pub fn latest_turn(messages: &[Arc<Message>]) -> String {
    format!("# Conversation\n{}\n\n# Instructions\n{LATEST_TURN}", written(messages))
}

pub fn merged(history: String, latest_turn: &str) -> String {
    let history = Summary { text: history, ..Summary::default() };
    let history = history.without_files();
    format!("{history}\n\n---\n\n**Turn Context (split turn):**\n\n{latest_turn}")
}

fn written(messages: &[Arc<Message>]) -> String {
    let paragraphs: Vec<_> = messages.iter().flat_map(|message| paragraphs(message)).collect();
    paragraphs.join("\n\n")
}

fn paragraphs(message: &Message) -> Vec<String> {
    let mut paragraphs = Vec::new();

    match message {
        Message::User { content } => {
            let mut said = String::new();
            for item in content {
                match item {
                    UserContent::ToolResult(result) => paragraphs.extend(returned(result)),
                    UserContent::Text { text } => said.push_str(text),
                    UserContent::Image(_) => {}
                }
            }
            if !said.is_empty() {
                paragraphs.push(format!("[User]: {said}"));
            }
        }
        Message::Assistant(reply) => {
            let texts: Vec<_> = reply.content.iter().filter_map(AssistantContent::as_text).collect();
            if !texts.is_empty() {
                paragraphs.push(format!("[Assistant]: {}", texts.join("\n")));
            }

            let argument = |(name, value): (&String, &Value)| format!("{name}={value}");
            let calls: Vec<_> = reply
                .tool_calls()
                .map(|call| {
                    let arguments: Vec<_> = call.arguments.iter().map(argument).collect();
                    format!("{}({})", call.name, arguments.join(", "))
                })
                .collect();
            if !calls.is_empty() {
                paragraphs.push(format!("[Assistant tool calls]: {}", calls.join("; ")));
            }
        }
    }

    paragraphs
}

fn returned(result: &ToolResult) -> Option<String> {
    let text: String = result
        .content
        .iter()
        .map(|content| match content {
            ToolContent::Text { text } => text.clone(),
            ToolContent::Json { value } => value.to_string(),
            ToolContent::Image(_) => String::new(),
        })
        .collect();

    (!text.is_empty()).then(|| format!("[Tool result]: {}", shortened(text)))
}

fn shortened(text: String) -> String {
    let length = text.encode_utf16().count();
    if length <= LONGEST_RESULT {
        return text;
    }

    let mut units = 0;
    let kept: String = text
        .chars()
        .take_while(|character| {
            units += character.len_utf16();
            units <= LONGEST_RESULT
        })
        .collect();
    format!("{kept}\n\n[... {} more characters truncated]", length - LONGEST_RESULT)
}
