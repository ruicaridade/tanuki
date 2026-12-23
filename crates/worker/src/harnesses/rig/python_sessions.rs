use std::collections::BTreeSet;
use std::slice;
use std::sync::Arc;

use base64::prelude::{BASE64_STANDARD, Engine};
use rig_bedrock::completion::PROVIDER_NAME;
use rig_core::message::{
    Api, AssistantContent, AssistantMessage, CallId, DocumentSourceKind, Image, ImageMediaType, Message,
    MimeType, Origin, Reasoning, ToolCall, ToolFunction, ToolName, ToolResult, ToolResultContent,
    UserContent,
};
use rig_memory::SummaryState;
use serde::Deserialize;
use serde_json::{Value, json};
use tanuki_protocol::TurnUsage;

use super::session::{Checkpoint, Session};

const CONVERSE: Api = Api::from_static("bedrock.converse");
const BEDROCK: &str = "bedrock";
const REDACTED: &str = "redacted_content";
const ATTACHMENT: &str = "[attachment]";

#[derive(Deserialize)]
struct SavedTurn {
    messages: Vec<SavedMessage>,
    #[serde(default)]
    usage: SavedUsage,
    #[serde(default)]
    runs: BTreeSet<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct SavedUsage {
    requests: u64,
    input_tokens: u64,
    cache_read_tokens: u64,
    cache_write_tokens: u64,
    output_tokens: u64,
    tool_calls: u64,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum SavedMessage {
    Request { parts: Vec<RequestPart>, run_id: Option<String> },
    Response { parts: Vec<ResponsePart>, run_id: Option<String>, model_name: Option<String> },
}

#[derive(Deserialize)]
#[serde(tag = "part_kind", rename_all = "kebab-case")]
enum RequestPart {
    UserPrompt {
        content: Value,
    },
    ToolReturn {
        tool_name: ToolName,
        tool_call_id: String,
        #[serde(default)]
        content: Value,
        #[serde(default)]
        outcome: String,
    },
    RetryPrompt {
        content: Value,
        tool_name: Option<ToolName>,
        tool_call_id: Option<String>,
    },
    Compaction {
        content: Option<String>,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Deserialize)]
#[serde(tag = "part_kind", rename_all = "kebab-case")]
enum ResponsePart {
    Text {
        content: String,
    },
    Thinking {
        content: String,
        id: Option<String>,
        signature: Option<String>,
        provider_name: Option<String>,
    },
    ToolCall {
        tool_name: ToolName,
        tool_call_id: String,
        #[serde(default)]
        args: Value,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Deserialize)]
struct Binary {
    data: String,
    media_type: String,
}

pub fn session(state: &Value) -> Result<Session, serde_json::Error> {
    Ok(converted(Vec::deserialize(state)?, &BTreeSet::new()).0)
}

pub fn checkpoint(saved: &Value) -> Result<Checkpoint, serde_json::Error> {
    let SavedTurn { messages, usage, runs } = SavedTurn::deserialize(saved)?;
    let (session, earlier) = converted(messages, &runs);

    Ok(Checkpoint { session, earlier, usage: usage.into() })
}

impl From<SavedUsage> for TurnUsage {
    fn from(usage: SavedUsage) -> Self {
        Self {
            requests: usage.requests,
            input_tokens: usage.input_tokens,
            cache_read_tokens: usage.cache_read_tokens,
            cache_write_tokens: usage.cache_write_tokens,
            output_tokens: usage.output_tokens,
            tool_calls: usage.tool_calls,
            cost_usd: None,
        }
    }
}

fn converted(saved: Vec<SavedMessage>, runs: &BTreeSet<String>) -> (Session, usize) {
    let summarized = saved.first().is_some_and(SavedMessage::is_summary);
    let of_this_turn = |message: &SavedMessage| message.run().is_some_and(|run| runs.contains(run));

    let mut messages = Vec::with_capacity(saved.len());
    let mut earlier = None;
    for message in saved {
        if earlier.is_none() && of_this_turn(&message) {
            earlier = Some(messages.len());
        }
        messages.extend(message.into_message().map(Arc::new));
    }

    let earlier = earlier.unwrap_or(messages.len());
    (Session { messages, summarized }, earlier)
}

impl SavedMessage {
    fn run(&self) -> Option<&str> {
        match self {
            Self::Request { run_id, .. } | Self::Response { run_id, .. } => run_id.as_deref(),
        }
    }

    fn is_summary(&self) -> bool {
        match self {
            Self::Request { parts, .. } => {
                matches!(parts.as_slice(), [RequestPart::Compaction { content: Some(text) }] if !text.is_empty())
            }
            Self::Response { .. } => false,
        }
    }

    fn into_message(self) -> Option<Message> {
        match self {
            Self::Request { parts, .. } => {
                let content: Vec<UserContent> =
                    parts.into_iter().flat_map(RequestPart::into_content).collect();

                (!content.is_empty()).then_some(Message::User { content })
            }
            Self::Response { parts, model_name, .. } => {
                let content: Vec<AssistantContent> =
                    parts.into_iter().filter_map(ResponsePart::into_content).collect();
                let origin = model_name.map(|model| Origin::new(CONVERSE, PROVIDER_NAME, model));

                (!content.is_empty())
                    .then(|| Message::Assistant(AssistantMessage::new(content).with_origin(origin)))
            }
        }
    }
}

impl RequestPart {
    fn into_content(self) -> Vec<UserContent> {
        match self {
            Self::UserPrompt { content } => items(&content).iter().map(prompt_item).collect(),
            Self::ToolReturn { tool_name, tool_call_id, content, outcome } => {
                let content = if items(&content).iter().any(|item| binary(item).is_some()) {
                    items(&content).iter().map(result_item).collect()
                } else {
                    vec![ToolResultContent::text(plain(&content))]
                };
                let is_error = matches!(outcome.as_str(), "failed" | "retried");

                vec![result(tool_name, &tool_call_id, content, is_error)]
            }
            Self::RetryPrompt { content, tool_name: Some(name), tool_call_id: Some(call) } => {
                vec![result(name, &call, vec![ToolResultContent::text(plain(&content))], true)]
            }
            Self::RetryPrompt { content, .. } => vec![UserContent::text(plain(&content))],
            Self::Compaction { content } => {
                let summary = content.and_then(|text| SummaryState::read(&text).message());
                summary.map(UserContent::text).into_iter().collect()
            }
            Self::Unknown => Vec::new(),
        }
    }
}

impl ResponsePart {
    fn into_content(self) -> Option<AssistantContent> {
        match self {
            Self::Text { content } => Some(AssistantContent::text(content)),
            Self::Thinking { content, id, signature, provider_name } => {
                let signature = signature.filter(|_| provider_name.as_deref() == Some(BEDROCK));
                Some(thinking(content, id.as_deref() == Some(REDACTED), signature))
            }
            Self::ToolCall { tool_name, tool_call_id, args } => {
                let function = ToolFunction::new(tool_name, args);
                Some(AssistantContent::ToolCall(ToolCall::from_wire(tool_call_id, function)))
            }
            Self::Unknown => None,
        }
    }
}

fn thinking(text: String, redacted: bool, signature: Option<String>) -> AssistantContent {
    let native = signature.map(|signature| {
        if redacted {
            json!({"reasoningContent": {"redactedContent": BASE64_STANDARD.encode(signature)}})
        } else {
            json!({"reasoningContent": {"reasoningText": {"text": text, "signature": signature}}})
        }
    });
    let reasoning = AssistantContent::Reasoning(Reasoning { redacted, ..Reasoning::new(text) });

    match native {
        Some(native) => reasoning.with_native(native),
        None => reasoning,
    }
}

fn result(name: ToolName, call: &str, content: Vec<ToolResultContent>, is_error: bool) -> UserContent {
    UserContent::ToolResult(ToolResult { call: CallId::from_wire(call), name, content, is_error })
}

fn prompt_item(item: &Value) -> UserContent {
    match item {
        Value::String(text) => UserContent::text(text),
        _ => binary(item)
            .and_then(|binary| image(&binary))
            .map_or_else(|| UserContent::text(ATTACHMENT), UserContent::Image),
    }
}

fn result_item(item: &Value) -> ToolResultContent {
    match binary(item) {
        Some(binary) => {
            image(&binary).map_or_else(|| ToolResultContent::text(ATTACHMENT), ToolResultContent::Image)
        }
        None => ToolResultContent::text(plain(item)),
    }
}

fn binary(item: &Value) -> Option<Binary> {
    if item.get("kind")? != "binary" {
        return None;
    }

    Binary::deserialize(item).ok()
}

fn image(binary: &Binary) -> Option<Image> {
    let media_type = ImageMediaType::from_mime_type(&binary.media_type)?;
    if !matches!(
        media_type,
        ImageMediaType::JPEG | ImageMediaType::PNG | ImageMediaType::GIF | ImageMediaType::WEBP
    ) {
        return None;
    }

    Some(Image {
        data: DocumentSourceKind::base64(binary.data.replace('-', "+").replace('_', "/")),
        media_type: Some(media_type),
        ..Image::default()
    })
}

fn items(content: &Value) -> &[Value] {
    match content {
        Value::Array(items) => items,
        single => slice::from_ref(single),
    }
}

fn plain(content: &Value) -> String {
    match content {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}
