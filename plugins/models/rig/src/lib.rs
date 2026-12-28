use std::collections::HashSet;
use std::sync::Arc;

use rig_core::catalog::ReasoningSupport;
use rig_core::completion::{CompletionRequest, CompletionResponse, Effort};
use rig_core::error::ProviderError;
use rig_core::message as rig;
use rig_core::message::{StopReason, turn_failure};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use tanuki_provider::{
    AssistantContent, AssistantMessage, ChatReply, ChatRequest, Message, ModelChoice, ModelError, Stop,
    ThinkingLevel, ToolCall, Usage, UserContent,
};

const USUAL: [Effort; 3] = [Effort::Low, Effort::Medium, Effort::High];

type Fields = Map<String, Value>;

pub fn with_efforts(choice: ModelChoice, support: &ReasoningSupport) -> ModelChoice {
    let (levels, default) = match support {
        ReasoningSupport::Unknown { default } => (USUAL.as_slice(), default),
        ReasoningSupport::Listed { levels, default, .. } => (levels.as_slice(), default),
        _ => return choice,
    };

    choice.with_thinking(levels.iter().map(Effort::as_str), default.as_ref().map(Effort::as_str))
}

pub fn effort(level: &ThinkingLevel) -> Option<Effort> {
    Effort::deserialize(json!(level)).ok()
}

pub fn request(request: ChatRequest) -> Result<CompletionRequest, ModelError> {
    let ChatRequest { instructions, messages, tools, max_output_tokens } = request;

    let mut local = HashSet::new();
    let messages = messages.iter().map(|message| sent(message, &mut local));
    let mut messages: Vec<_> = messages.collect::<Result<_, _>>().map_err(unsendable)?;
    let last = messages.pop().ok_or_else(|| ModelError::Refused("There is nothing to answer".to_owned()))?;
    let tools: Vec<rig_core::completion::ToolDefinition> =
        serde_json::from_value(json!(tools)).map_err(unsendable)?;

    let request = CompletionRequest::new(last)
        .messages(messages.into_iter().map(Arc::new))
        .preamble(instructions)
        .tools(tools);
    Ok(match max_output_tokens {
        Some(tokens) => request.max_tokens(tokens),
        None => request,
    })
}

pub fn reply(response: &CompletionResponse) -> Result<ChatReply, ModelError> {
    let stop = response.stop();
    if let Some(reason) = turn_failure(&response.choice, Some(&stop), response.finish_reason().as_ref()) {
        return Err(ModelError::Answer(reason));
    }

    let said = response.head().with_content(response.choice.clone());
    let AssistantMessage { content, vendor } =
        if said.is_empty_turn() { AssistantMessage::default() } else { received(said)? };
    let usage = Usage {
        input_tokens: response.usage.input_tokens,
        cache_read_tokens: response.usage.cached_input_tokens,
        cache_write_tokens: response.usage.cache_creation_input_tokens,
        output_tokens: response.usage.output_tokens,
    };
    let stop = if stop == StopReason::Length { Stop::OutOfTokens } else { Stop::Finished };

    Ok(ChatReply { content, usage, stop, vendor })
}

pub fn failure(error: &ProviderError) -> ModelError {
    let is_refused = error.provider_response_status().is_some_and(|status| status.is_client_error());

    if error.report().is_context_overflow() {
        ModelError::Overflow(error.to_string())
    } else if (is_refused && !error.is_retryable()) || matches!(error, ProviderError::UnsupportedOption(_)) {
        ModelError::Rejected(error.to_string())
    } else {
        ModelError::Unavailable(error.to_string())
    }
}

pub fn received(message: rig::AssistantMessage) -> Result<AssistantMessage, ModelError> {
    let unreadable = |error: serde_json::Error| ModelError::Answer(error.to_string());
    let mut content = Vec::with_capacity(message.content.len());

    for block in &message.content {
        let mut vendor = fields(json!(block));
        content.push(match block {
            rig::AssistantContent::Text(said) => {
                let vendor = left(vendor, &["type", "text"]);
                AssistantContent::Text { text: said.text.clone(), vendor }
            }
            rig::AssistantContent::Reasoning(thought) => AssistantContent::Reasoning {
                text: thought.text.clone(),
                redacted: thought.redacted,
                vendor: left(vendor, &["type", "text", "redacted"]),
            },
            rig::AssistantContent::ToolCall(call) => {
                if call.id.is_local() {
                    vendor.insert("local".to_owned(), true.into());
                }
                AssistantContent::ToolCall(ToolCall {
                    id: call.id.wire().into_owned(),
                    name: call.function.name.as_str().to_owned(),
                    arguments: call.function.arguments.clone(),
                    invalid_arguments: call.function.invalid_arguments.clone(),
                    vendor: left(vendor, &["type", "id", "function"]),
                })
            }
            _ => AssistantContent::Opaque { vendor: vendor.into() },
        });
    }

    let about = serde_json::to_value(message.with_content(Vec::new())).map_err(unreadable)?;
    Ok(AssistantMessage { content, vendor: left(fields(about), &["content"]) })
}

fn sent(message: &Message, local: &mut HashSet<String>) -> Result<rig::Message, serde_json::Error> {
    let (content, vendor) = match message {
        Message::User { content } => {
            let content: Vec<_> = content.iter().map(|content| told(content, local)).collect();
            return serde_json::from_value(json!({ "role": "user", "content": content }));
        }
        Message::Assistant(AssistantMessage { content, vendor }) => (content, vendor),
    };

    let blocks: Vec<_> = content.iter().map(said).collect();
    let mut whole = vendor.clone().map(fields).unwrap_or_default();
    whole.insert("role".to_owned(), "assistant".into());
    whole.insert("content".to_owned(), blocks.into());
    let calls = content.iter().filter_map(AssistantContent::as_tool_call);

    if let Ok(message) = serde_json::from_value(whole.into()) {
        local.extend(calls.filter(|call| is_local(call)).map(|call| call.id.clone()));
        return Ok(message);
    }

    let plain = content.iter().filter_map(|block| {
        Some(match block.clone() {
            AssistantContent::Text { text, .. } => AssistantContent::text(text),
            AssistantContent::Reasoning { text, redacted, .. } => {
                AssistantContent::Reasoning { text, redacted, vendor: None }
            }
            AssistantContent::ToolCall(call) => AssistantContent::ToolCall(ToolCall { vendor: None, ..call }),
            AssistantContent::Opaque { .. } => return None,
        })
    });
    let blocks: Vec<_> = plain.map(|block| said(&block)).collect();
    serde_json::from_value(json!({ "role": "assistant", "content": blocks }))
}

fn told(content: &UserContent, local: &HashSet<String>) -> Value {
    let mut told = json!(content);
    if let UserContent::ToolResult(result) = content {
        told["call"] = call_id(&result.call, local.contains(&result.call));
    }
    told
}

fn said(content: &AssistantContent) -> Value {
    let (known, vendor) = match content {
        AssistantContent::Text { text, vendor } => (json!({ "type": "text", "text": text }), vendor),
        AssistantContent::Reasoning { text, redacted, vendor } => {
            (json!({ "type": "reasoning", "text": text, "redacted": redacted }), vendor)
        }
        AssistantContent::ToolCall(call) => {
            let ToolCall { id, name, arguments, invalid_arguments, vendor } = call;
            let mut function = json!({ "name": name, "arguments": arguments });
            if let Some(text) = invalid_arguments {
                function["invalid_arguments"] = text.as_str().into();
            }
            let id = call_id(id, is_local(call));
            (json!({ "type": "toolcall", "id": id, "function": function }), vendor)
        }
        AssistantContent::Opaque { vendor } => return vendor.clone(),
    };

    let mut said = vendor.clone().map(fields).unwrap_or_default();
    said.extend(fields(known));
    said.into()
}

fn call_id(id: &str, is_local: bool) -> Value {
    if is_local { json!({ "local": id }) } else { json!({ "provider": id }) }
}

fn is_local(call: &ToolCall) -> bool {
    call.vendor.as_ref().is_some_and(|vendor| vendor["local"] == true)
}

fn fields(value: Value) -> Fields {
    match value {
        Value::Object(fields) => fields,
        _ => Fields::new(),
    }
}

fn left(mut fields: Fields, known: &[&str]) -> Option<Value> {
    fields.retain(|name, _| !known.contains(&name.as_str()));
    (!fields.is_empty()).then(|| fields.into())
}

fn unsendable(error: serde_json::Error) -> ModelError {
    ModelError::Refused(format!("The conversation can't be sent to the model: {error}"))
}
