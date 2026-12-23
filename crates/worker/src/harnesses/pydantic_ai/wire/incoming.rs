use base64::prelude::{BASE64_STANDARD, Engine};
use rig_core::completion::{CompletionResponse, FinishReason, Usage};
use rig_core::message::{AssistantContent, DocumentSourceKind, Image, ImageMediaType, ToolResultContent};
use serde_json::{Map, Value, json};

use super::{CONTEXT, PROVIDER, thinking};
use crate::harnesses::pydantic_ai::messages::{
    Binary, ModelResponse, ResponsePart, Text, Tokens, ToolCall, now,
};

pub fn response(reply: &CompletionResponse, model: &str, run: Option<&str>) -> ModelResponse {
    let details = reply
        .origin
        .context
        .and_then(|context| serde_json::to_value(context).ok())
        .map(|context| Map::from_iter([(CONTEXT.to_owned(), context)]));

    ModelResponse {
        parts: reply.choice.iter().filter_map(part).collect(),
        usage: tokens(&reply.usage),
        model_name: Some(model.to_owned()),
        provider_name: Some(PROVIDER.to_owned()),
        provider_details: details,
        provider_response_id: reply.provider_request_id.clone(),
        finish_reason: reply.finish_reason().and_then(finish_reason).map(str::to_owned),
        run_id: run.map(str::to_owned),
        rest: Map::from_iter([("timestamp".to_owned(), now())]),
    }
}

fn part(block: &AssistantContent) -> Option<ResponsePart> {
    match block {
        AssistantContent::Text(text) => Some(ResponsePart::Text(Text {
            content: text.text.clone(),
            rest: Map::new(),
        })),
        AssistantContent::Reasoning(reasoning) => {
            thinking::record(block, reasoning).map(ResponsePart::Thinking)
        }
        AssistantContent::ToolCall(call) => Some(ResponsePart::ToolCall(ToolCall {
            tool_name: call.function.name.as_str().to_owned(),
            args: match &call.function.invalid_arguments {
                Some(text) => Value::String(text.clone()),
                None => Value::Object(call.function.arguments.clone()),
            },
            tool_call_id: call.id.wire().into_owned(),
            rest: Map::new(),
        })),
        _ => None,
    }
}

fn tokens(usage: &Usage) -> Tokens {
    Tokens {
        input_tokens: usage.input_tokens.unwrap_or_default(),
        cache_write_tokens: usage.cache_creation_input_tokens.unwrap_or_default(),
        cache_read_tokens: usage.cached_input_tokens.unwrap_or_default(),
        output_tokens: usage.output_tokens.unwrap_or_default(),
        ..Tokens::default()
    }
}

fn finish_reason(reason: FinishReason) -> Option<&'static str> {
    match reason {
        FinishReason::Stop => Some("stop"),
        FinishReason::Length => Some("length"),
        FinishReason::ToolCalls => Some("tool_call"),
        FinishReason::ContentFilter => Some("content_filter"),
        _ => None,
    }
}

pub fn answer_content(content: &[ToolResultContent]) -> Value {
    match content {
        [single] => answer_item(single),
        several => several.iter().map(answer_item).collect(),
    }
}

fn answer_item(content: &ToolResultContent) -> Value {
    match content {
        ToolResultContent::Text(text) => Value::String(text.text.clone()),
        ToolResultContent::Json { value } => value.clone(),
        ToolResultContent::Image(image) => {
            binary(image).map_or_else(|| Value::from("[image]"), |binary| json!(binary))
        }
    }
}

fn binary(image: &Image) -> Option<Binary> {
    let DocumentSourceKind::Base64(data) = &image.data else {
        return None;
    };
    let media_type = match image.media_type.as_ref()? {
        ImageMediaType::JPEG => "image/jpeg",
        ImageMediaType::PNG => "image/png",
        ImageMediaType::GIF => "image/gif",
        ImageMediaType::WEBP => "image/webp",
        _ => return None,
    };

    Some(Binary::new(&BASE64_STANDARD.decode(data).ok()?, media_type))
}
