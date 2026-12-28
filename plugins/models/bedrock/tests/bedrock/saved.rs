use std::fs;
use std::path::Path;
use std::sync::Arc;

use serde_json::{Value, json};
use tanuki_bedrock::Bedrock;
use tanuki_provider::{
    ChatReply, ChatRequest, Message, ModelRequest, Provider, Session, ToolAnnotations, ToolDefinition, Uuid,
};

use crate::fake_aws::FakeAws;

const FILES: [&str; 2] = ["signed.json", "bound.json"];
const PIXEL: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

async fn ask(bedrock: &Bedrock, model: &str, messages: &[Arc<Message>]) -> ChatReply {
    let schema =
        json!({"type": "object", "properties": {"city": {"type": "string"}, "days": {"type": "number"}}});
    let tool = |name: &str, description: &str, annotations| {
        Arc::new(ToolDefinition {
            name: name.to_owned(),
            description: description.to_owned(),
            parameters: schema.clone(),
            annotations,
        })
    };
    let hints = ToolAnnotations {
        read_only_hint: Some(true),
        title: Some("Forecast".to_owned()),
        ..Default::default()
    };
    let request = ChatRequest {
        instructions: "Be brief.".to_owned(),
        messages: messages.to_vec(),
        tools: vec![
            tool("forecast", "Forecasts rain", hints),
            tool("photo", "Takes a photo", Default::default()),
        ],
        max_output_tokens: None,
    };
    bedrock
        .select(ModelRequest { model, thinking: Some(&"high".parse().unwrap()), bot: Uuid::nil() })
        .unwrap()
        .ask(request)
        .await
        .unwrap()
}

fn message(value: Value) -> Arc<Message> {
    Arc::new(serde_json::from_value(value).unwrap())
}

fn conversation(aws: &FakeAws) -> Value {
    aws.replies(
        json!([
            {"reasoningContent": {"reasoningText": {"text": "Look first.", "signature": "c2lnbmF0dXJl"}}},
            {"reasoningContent": {"redactedContent": "cmVkYWN0ZWQ="}},
            {"text": "Checking."},
            {"toolUse": {
                "toolUseId": "tooluse_1",
                "name": "forecast",
                "input": {"days": 2.0, "city": "Porto", "a": {"z": 1, "b": [null, 1.5]}},
            }},
            {"toolUse": {"toolUseId": "tooluse_2", "name": "photo", "input": {}}},
        ]),
        "tool_use",
    );
    aws.replies(
        json!([
            {"reasoningContent": {"reasoningText": {"text": "It rains.", "signature": "c2Vjb25k"}}},
            {"text": "Rain, então ☔."},
        ]),
        "end_turn",
    );
    aws.says("Sun.");
    json!({"type": "image", "data": {"type": "base64", "value": PIXEL}, "media_type": "png"})
}

fn recorded(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/saved").join(name);
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

#[tokio::test]
async fn a_conversation_from_the_earlier_format_is_sent_as_it_was() {
    for name in FILES {
        let recorded = recorded(name);
        let aws = FakeAws::start().await;
        let bedrock = Bedrock::new(&aws.configuration());
        aws.says("Sun.");

        let mut messages = bedrock.open_session(&recorded["session"]).unwrap().messages;
        messages.push(Arc::new(Message::user("And tomorrow?")));
        ask(&bedrock, recorded["model"].as_str().unwrap(), &messages).await;

        assert_eq!(aws.records().requests[0], recorded["request"], "{name}");
    }
}

#[tokio::test]
async fn a_conversation_is_sent_back_as_it_was_after_every_save() {
    for name in FILES {
        let recorded = recorded(name);
        let model = recorded["model"].as_str().unwrap();
        let aws = FakeAws::start().await;
        let bedrock = Bedrock::new(&aws.configuration());
        let image = conversation(&aws);
        let saved = |messages: &Vec<Arc<Message>>| {
            let session = Session { messages: messages.clone(), summarized: false };
            bedrock.open_session(&json!(session)).unwrap().messages
        };

        let mut messages = vec![message(json!({"role": "user", "content": [
            {"type": "text", "text": "Will it rain here?"},
            image,
        ]}))];
        messages.push(Arc::new(ask(&bedrock, model, &messages).await.message()));
        messages.push(message(json!({"role": "user", "content": [
            {"type": "toolresult", "call": "tooluse_1", "name": "forecast", "content": [
                {"type": "json", "value": {"rain": 0.5, "at": [1, 2.0]}},
                {"type": "text", "text": "Likely"},
            ]},
            {
                "type": "toolresult",
                "call": "tooluse_2",
                "name": "photo",
                "content": [image],
                "is_error": true,
            },
            {"type": "text", "text": "Hurry"},
        ]})));
        messages = saved(&messages);
        messages.push(Arc::new(ask(&bedrock, model, &messages).await.message()));
        messages = saved(&messages);
        messages.push(Arc::new(Message::user("And tomorrow?")));
        ask(&bedrock, model, &messages).await;

        assert_eq!(aws.records().requests[2], recorded["request"], "{name}");
    }
}
