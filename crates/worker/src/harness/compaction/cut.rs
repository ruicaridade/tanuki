use std::collections::BTreeSet;
use std::sync::Arc;

use serde_json::Value;
use tanuki_protocol::{EDIT_TOOL, READ_TOOL, WRITE_TOOL};
use tanuki_provider::{Message, Summary, UserContent};

use super::tokens;

pub struct Compaction {
    pub replaced: usize,
    pub history: Vec<Arc<Message>>,
    pub latest_turn: Vec<Arc<Message>>,
    pub previous: Option<Summary>,
    pub read_files: Vec<String>,
    pub modified_files: Vec<String>,
}

#[derive(Default)]
struct Files {
    read: BTreeSet<String>,
    modified: BTreeSet<String>,
}

impl Compaction {
    pub fn prepare(
        messages: &[Arc<Message>],
        is_summarized: bool,
        kept_tokens: u64,
        overflowed: bool,
    ) -> Option<Self> {
        let start = usize::from(is_summarized);
        if is_summarized && messages.len() == start && !overflowed {
            return None;
        }

        let replaced = first_kept(messages, start, kept_tokens, overflowed);
        if replaced <= start {
            return None;
        }

        let turn_start = split_turn_start(messages, start, replaced).unwrap_or(replaced);
        let history = messages[start..turn_start].to_vec();
        let latest_turn = messages[turn_start..replaced].to_vec();
        let previous = messages.first().filter(|_| is_summarized).map(|summary| summary_in(summary));

        let mut files = Files::default();
        if let Some(summary) = &previous {
            files.read.extend(summary.read_files.iter().cloned());
            files.modified.extend(summary.modified_files.iter().cloned());
        }
        messages[start..replaced].iter().for_each(|message| files.collect(message));

        Some(Self {
            replaced,
            history,
            latest_turn,
            previous,
            read_files: files.read.difference(&files.modified).cloned().collect(),
            modified_files: files.modified.into_iter().collect(),
        })
    }
}

impl Files {
    fn collect(&mut self, message: &Message) {
        let Message::Assistant(reply) = message else {
            return;
        };

        for call in reply.tool_calls() {
            let path = call.arguments.get("path").and_then(Value::as_str);
            let Some(path) = path.filter(|path| Summary::lists(path)) else {
                continue;
            };

            match call.name.as_str() {
                READ_TOOL => self.read.insert(path.to_owned()),
                WRITE_TOOL | EDIT_TOOL => self.modified.insert(path.to_owned()),
                _ => continue,
            };
        }
    }
}

fn first_kept(messages: &[Arc<Message>], start: usize, kept_tokens: u64, overflowed: bool) -> usize {
    let end = messages.len();
    let allowed = cut_points(messages);
    let points: Vec<_> = (start..end).filter(|&index| allowed[index]).collect();
    let (Some(&first), Some(&last)) = (points.first(), points.last()) else {
        return start;
    };

    let mut counted = 0;
    for index in (start..end).rev() {
        let tokens = tokens::in_message(&messages[index]);
        counted += tokens;
        if tokens == 0 || counted < kept_tokens {
            continue;
        }

        let cut = points.iter().copied().find(|&point| point >= index).unwrap_or(last);
        return if overflowed && cut + 1 == end { end } else { cut };
    }

    first
}

fn cut_points(messages: &[Arc<Message>]) -> Vec<bool> {
    let mut allowed: Vec<_> = messages.iter().map(|message| !has_results(message)).collect();
    let mut calls = Vec::new();

    for (index, message) in messages.iter().enumerate() {
        match message.as_ref() {
            Message::Assistant(reply) => calls.extend(reply.tool_calls().map(|call| (index, &call.id))),
            Message::User { content } => {
                for item in content {
                    let UserContent::ToolResult(result) = item else {
                        continue;
                    };
                    if let Some((called, _)) = calls.iter().rev().find(|(_, id)| **id == result.call) {
                        allowed[called + 1..=index].fill(false);
                    }
                }
            }
        }
    }

    allowed
}

fn split_turn_start(messages: &[Arc<Message>], start: usize, kept: usize) -> Option<usize> {
    let starts_turn = |index: usize| {
        messages
            .get(index)
            .is_some_and(|message| matches!(message.as_ref(), Message::User { .. }) && !has_results(message))
    };
    if starts_turn(kept) {
        return None;
    }

    (start..messages.len().min(kept + 1)).rev().find(|&index| starts_turn(index))
}

fn has_results(message: &Message) -> bool {
    match message {
        Message::User { content } => content.iter().any(|item| matches!(item, UserContent::ToolResult(_))),
        Message::Assistant(_) => false,
    }
}

fn summary_in(message: &Message) -> Summary {
    let text = match message {
        Message::User { content } => content.iter().find_map(|item| match item {
            UserContent::Text { text } => Some(text.as_str()),
            UserContent::Image(_) | UserContent::ToolResult(_) => None,
        }),
        Message::Assistant(_) => None,
    };

    text.map(Summary::read).unwrap_or_default()
}
