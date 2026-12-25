use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;

use rig_core::message::{AssistantContent, Message, ToolResult, UserContent};
use serde_json::{Value, json};

use super::parts::Part;

const OPENING: &str = "The conversation so far is between the markers, one JSON object a line. What is \
                       marked as yours is what you wrote and called yourself.";
const GO_ON: &str = "Go on from where the conversation stops. Every call in it has run and its result is there, so \
                     use those results and don't repeat a call.";

#[derive(Clone, Debug)]
pub enum Item {
    Said(String),
    Called { id: String, name: String, arguments: Value },
    Answered(ToolResult),
    Told(Part),
}

impl Item {
    pub fn read(messages: &[Arc<Message>]) -> Vec<Self> {
        let read = |message: &Arc<Message>| match message.as_ref() {
            Message::User { content } => content.iter().filter_map(Self::of_user).collect(),
            Message::Assistant(reply) => Self::of_reply(&reply.content),
            _ => Vec::new(),
        };

        messages.iter().flat_map(read).collect()
    }

    pub fn of_reply(content: &[AssistantContent]) -> Vec<Self> {
        let item = |content: &AssistantContent| match content {
            AssistantContent::Text(said) if !said.text.trim().is_empty() => {
                Some(Self::Said(said.text.clone()))
            }
            AssistantContent::ToolCall(call) => Some(Self::Called {
                id: call.id.wire().into_owned(),
                name: call.function.name.as_str().to_owned(),
                arguments: Value::Object(call.function.arguments.clone()),
            }),
            _ => None,
        };

        content.iter().filter_map(item).collect()
    }

    fn of_user(content: &UserContent) -> Option<Self> {
        match content {
            UserContent::ToolResult(result) => Some(Self::Answered(result.clone())),
            other => Part::of_user(other).map(Self::Told),
        }
    }

    pub fn digest(&self) -> u64 {
        let mut hasher = DefaultHasher::new();

        match self {
            Self::Said(text) => (0, text).hash(&mut hasher),
            Self::Called { id, name, arguments } => (1, id, name, arguments.to_string()).hash(&mut hasher),
            Self::Answered(result) => (2, result.call.wire(), Part::of_result(result)).hash(&mut hasher),
            Self::Told(part) => (3, part).hash(&mut hasher),
        }

        hasher.finish()
    }

    fn line(&self, images: &mut Vec<Part>) -> Value {
        match self {
            Self::Said(text) => json!({ "you_wrote": text }),
            Self::Called { id, name, arguments } => {
                json!({ "you_called": name, "id": id, "with": arguments })
            }
            Self::Answered(result) => {
                let parts = Part::of_result(result);
                let content: Vec<_> = parts.into_iter().map(|part| describe(part, images)).collect();
                let outcome = if result.is_error { "failed" } else { "returned" };
                json!({ "result_of": result.name.as_str(), "id": result.call.wire(), outcome: content.join("\n") })
            }
            Self::Told(part) => json!({ "user_wrote": describe(part.clone(), images) }),
        }
    }
}

pub fn write_out(items: &[Item]) -> Vec<Part> {
    let is_told = |item: &Item| matches!(item, Item::Told(_));
    let newest = items.iter().rposition(|item| !is_told(item)).map_or(0, |last| last + 1);
    let (earlier, newest) = items.split_at(newest);
    let newest = newest.iter().filter_map(|item| match item {
        Item::Told(part) => Some(part.clone()),
        _ => None,
    });

    if earlier.is_empty() {
        return newest.collect();
    }

    let mut images = Vec::new();
    let lines: Vec<_> =
        earlier.iter().map(|item| item.line(&mut images).to_string().replace('<', "\\u003c")).collect();
    let written = format!("{OPENING}\n\n<conversation>\n{}\n</conversation>", lines.join("\n"));
    let mut parts = vec![Part::Text(written)];
    parts.extend(images);
    let asked = parts.len();
    parts.extend(newest);

    if parts.len() == asked {
        parts.push(Part::Text(GO_ON.to_owned()));
    }
    parts
}

fn describe(part: Part, images: &mut Vec<Part>) -> String {
    match part {
        Part::Text(text) => text,
        image @ Part::Image { .. } => {
            images.push(image);
            format!("[Image {} of those after the conversation]", images.len())
        }
    }
}
