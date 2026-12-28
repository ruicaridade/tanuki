use std::sync::Arc;

use axum::http::StatusCode;
use serde_json::{Value, json};
use tanuki_bedrock::{Bedrock, BedrockChoice, ReasoningStyle};
use tanuki_provider::{
    ChatReply, ChatRequest, Message, ModelError, ModelRequest, Provider, Session, ToolDefinition, Uuid,
};

use crate::fake_aws::FakeAws;
use crate::python_sessions::fixture;

const MODEL: &str = "eu.anthropic.claude-sonnet-5-v1:0";

async fn ask(
    bedrock: &Bedrock,
    model: &str,
    mut messages: Vec<Arc<Message>>,
) -> Result<ChatReply, ModelError> {
    messages.push(Arc::new(Message::user("And tomorrow?")));
    let forecast = ToolDefinition {
        name: "forecast".to_owned(),
        description: "Forecasts rain".to_owned(),
        parameters: json!({"type": "object"}),
        annotations: Default::default(),
    };
    let request = ChatRequest {
        instructions: "Be brief.".to_owned(),
        messages,
        tools: vec![Arc::new(forecast)],
        max_output_tokens: None,
    };
    bedrock
        .select(ModelRequest { model, thinking: Some(&"high".parse().unwrap()), bot: Uuid::nil() })?
        .ask(request)
        .await
}

fn conversation(bedrock: &Bedrock) -> Session {
    bedrock.open_session(&fixture("conversation.json")).unwrap()
}

#[tokio::test]
async fn bedrock_gets_the_messages_python_would_send() {
    let aws = FakeAws::start().await;
    aws.says("Sun.");
    let bedrock = Bedrock::new(&aws.configuration());

    ask(&bedrock, MODEL, conversation(&bedrock).messages).await.unwrap();

    let mut request = aws.records().requests[0].clone();
    assert_eq!(request["system"][0]["text"], "Be brief.");
    assert!(request.to_string().contains("cachePoint"));

    let mut sent = request["messages"].take();
    let messages = sent.as_array_mut().unwrap();
    messages.pop();
    for message in messages {
        let blocks = message["content"].as_array_mut().unwrap();
        blocks.retain(|block| block.get("cachePoint").is_none());
        for block in blocks {
            if let Some(answer) = block.get_mut("toolResult") {
                let status = answer["status"].as_str().unwrap_or("success").to_owned();
                answer["status"] = status.into();
            }
        }
    }
    assert_eq!(sent, fixture("converse.json"), "{sent:#}");
}

#[tokio::test]
async fn thinking_is_sent_back_signed_after_it_was_saved() {
    let aws = FakeAws::start().await;
    let thinking = json!([
        {"reasoningContent": {"reasoningText": {"text": "Look first.", "signature": "c2lnbmF0dXJl"}}},
        {"reasoningContent": {"redactedContent": "cmVkYWN0ZWQ="}},
        {"text": "Rain."},
    ]);
    aws.replies(thinking.clone(), "end_turn");
    aws.says("Sun.");
    let bedrock = Bedrock::new(&aws.configuration());

    let reply = ask(&bedrock, MODEL, Vec::new()).await.unwrap();
    let messages = vec![Arc::new(Message::user("Now?")), Arc::new(reply.message())];
    let session = bedrock.open_session(&json!(Session { messages, summarized: false })).unwrap();
    ask(&bedrock, MODEL, session.messages).await.unwrap();

    let sent = &aws.records().requests[1]["messages"][1]["content"];
    let blocks: Vec<&Value> =
        sent.as_array().unwrap().iter().filter(|block| block.get("cachePoint").is_none()).collect();
    assert_eq!(json!(blocks), thinking);
}

#[tokio::test]
async fn a_choice_sets_how_hard_the_model_thinks() {
    let aws = FakeAws::start().await;
    aws.says("Sun.");
    let choice = BedrockChoice::new(MODEL, ReasoningStyle::OutputConfig);
    let bedrock = Bedrock::new(&aws.configuration()).with_choices([choice]);

    ask(&bedrock, MODEL, Vec::new()).await.unwrap();

    let fields = aws.records().requests[0]["additionalModelRequestFields"].clone();
    assert_eq!(fields["output_config"]["effort"], "high");
    assert_eq!(bedrock.models().await.unwrap()[0].model_id, MODEL);
}

#[tokio::test]
async fn a_model_that_does_not_cache_is_not_asked_to() {
    let aws = FakeAws::start().await;
    aws.says("Sun.");
    let bedrock = Bedrock::new(&aws.configuration());

    ask(&bedrock, "eu.amazon.nova-micro-v1:0", conversation(&bedrock).messages).await.unwrap();

    assert!(!aws.records().requests[0].to_string().contains("cachePoint"));
}

#[tokio::test]
async fn a_refused_request_is_final() {
    let aws = FakeAws::start().await;
    aws.refuses(StatusCode::BAD_REQUEST, "no such model");

    let failure = ask(&Bedrock::new(&aws.configuration()), MODEL, Vec::new()).await.unwrap_err();

    assert!(failure.is_permanent());
}
