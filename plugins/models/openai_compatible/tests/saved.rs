use std::collections::VecDeque;
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};

use axum::Router;
use axum::extract::{Request, State};
use axum::response::IntoResponse;
use serde_json::{Value, json};
use tanuki_openai_compatible::{Api, OpenAiCompatible, OpenAiCompatibleSettings};
use tanuki_provider::{
    ChatReply, ChatRequest, Message, ModelRequest, Provider, Session, ToolDefinition, Uuid,
};
use tokio::net::TcpListener;

const PIXEL: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";

#[derive(Clone, Default)]
struct Service {
    replies: Arc<Mutex<VecDeque<String>>>,
    requests: Arc<Mutex<Vec<Value>>>,
}

async fn answer(State(service): State<Service>, request: Request) -> impl IntoResponse {
    if request.uri().path() == "/models" {
        return ([("content-type", "application/json")], json!({"data": [{"id": "example", "architecture": {"input_modalities": ["text", "image"]}, "supported_parameters": ["tools", "reasoning"]}]}).to_string());
    }
    let body = axum::body::to_bytes(request.into_body(), usize::MAX).await.unwrap();
    service.requests.lock().unwrap().push(serde_json::from_slice(&body).unwrap());
    ([("content-type", "text/event-stream")], service.replies.lock().unwrap().pop_front().unwrap())
}

async fn ask(provider: &OpenAiCompatible, messages: &[Arc<Message>]) -> ChatReply {
    let schema =
        json!({"type": "object", "properties": {"city": {"type": "string"}, "days": {"type": "number"}}});
    let tool = |name: &str, description: &str| {
        Arc::new(ToolDefinition {
            name: name.to_owned(),
            description: description.to_owned(),
            parameters: schema.clone(),
            annotations: Default::default(),
        })
    };
    let request = ChatRequest {
        instructions: "Be brief.".to_owned(),
        messages: messages.to_vec(),
        tools: vec![tool("forecast", "Forecasts rain"), tool("photo", "Takes a photo")],
        max_output_tokens: None,
    };
    provider
        .select(ModelRequest { model: "example", thinking: None, bot: Uuid::nil() })
        .unwrap()
        .ask(request)
        .await
        .unwrap()
}

fn message(value: Value) -> Arc<Message> {
    Arc::new(serde_json::from_value(value).unwrap())
}

fn chunks(events: Vec<Value>) -> String {
    events.iter().map(|event| format!("data: {event}\n\n")).collect::<String>() + "data: [DONE]\n\n"
}

fn chat(deltas: Vec<Value>, stop: &str) -> String {
    let chunk = |delta: Value, stop: Value| json!({"id": "chat-1", "object": "chat.completion.chunk", "created": 1, "model": "example-1", "choices": [{"index": 0, "delta": delta, "finish_reason": stop}]});
    let mut events: Vec<Value> = deltas.into_iter().map(|delta| chunk(delta, Value::Null)).collect();
    events.push(chunk(json!({}), stop.into()));
    events.push(json!({"id": "chat-1", "object": "chat.completion.chunk", "created": 1, "model": "example-1", "choices": [], "usage": {"prompt_tokens": 100, "completion_tokens": 20, "total_tokens": 120, "prompt_tokens_details": {"cached_tokens": 60}}}));
    chunks(events)
}

fn responses(id: &str, output: Vec<Value>) -> String {
    let response = |status: &str, output: &[Value]| {
        json!({"id": id, "object": "response", "created_at": 1, "model": "example-1", "status": status, "output": output,
        "usage": {"input_tokens": 100, "output_tokens": 20, "total_tokens": 120, "input_tokens_details": {"cached_tokens": 60}, "output_tokens_details": {"reasoning_tokens": 5}}})
    };
    let mut events = vec![
        json!({"type": "response.created", "sequence_number": 0, "response": response("in_progress", &[])}),
    ];
    for (index, item) in output.iter().enumerate() {
        events.push(json!({"type": "response.output_item.added", "sequence_number": events.len(), "output_index": index, "item": item}));
        events.push(json!({"type": "response.output_item.done", "sequence_number": events.len(), "output_index": index, "item": item}));
    }
    events.push(json!({"type": "response.completed", "sequence_number": events.len(), "response": response("completed", &output)}));
    events
        .iter()
        .map(|event| format!("event: {}\ndata: {event}\n\n", event["type"].as_str().unwrap()))
        .collect()
}

fn chat_replies() -> Vec<String> {
    vec![
        chat(
            vec![
                json!({"role": "assistant", "reasoning_content": "Look "}),
                json!({"reasoning_content": "first."}),
                json!({"content": "Checking."}),
                json!({"tool_calls": [{"index": 0, "id": "call_1", "type": "function", "function": {"name": "forecast", "arguments": "{\"days\": 2.0,"}}]}),
                json!({"tool_calls": [{"index": 0, "function": {"arguments": " \"city\": \"Porto\"}"}}]}),
                json!({"tool_calls": [{"index": 1, "type": "function", "function": {"name": "photo", "arguments": "{}"}}]}),
                json!({"tool_calls": [{"index": 2, "id": "call_3", "type": "function", "function": {"name": "forecast", "arguments": "{\"city\": Porto}"}}]}),
            ],
            "tool_calls",
        ),
        chat(vec![json!({"reasoning_content": "It rains."}), json!({"content": "Rain, então ☔."})], "stop"),
        chat(vec![json!({"content": "Sun."})], "stop"),
    ]
}

fn responses_replies() -> Vec<String> {
    let said = |id: &str, text: &str, annotations: Value| json!({"type": "message", "id": id, "role": "assistant", "status": "completed", "content": [{"type": "output_text", "text": text, "annotations": annotations}]});

    vec![
        responses(
            "resp_1",
            vec![
                json!({"type": "reasoning", "id": "rs_1", "summary": [{"type": "summary_text", "text": "Look first."}], "encrypted_content": "ZW5jcnlwdGVk"}),
                json!({"type": "web_search_call", "id": "ws_1", "status": "completed", "action": {"type": "search", "query": "rain"}}),
                said(
                    "msg_1",
                    "Checking.",
                    json!([{"type": "url_citation", "start_index": 0, "end_index": 8, "url": "https://example.com/", "title": "Example"}]),
                ),
                json!({"type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "forecast", "arguments": "{\"days\": 2.0, \"city\": \"Porto\"}", "status": "completed"}),
                json!({"type": "function_call", "id": "fc_2", "call_id": "call_2", "name": "photo", "arguments": "{}", "status": "completed"}),
            ],
        ),
        responses(
            "resp_2",
            vec![
                json!({"type": "reasoning", "id": "rs_2", "summary": [], "encrypted_content": "c2Vjb25k"}),
                said("msg_2", "Rain, então ☔.", json!([])),
            ],
        ),
        responses("resp_3", vec![said("msg_3", "Sun.", json!([]))]),
    ]
}

async fn start(api: Api, replies: Vec<String>) -> (Service, OpenAiCompatible) {
    let service = Service::default();
    service.replies.lock().unwrap().extend(replies);

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let router = Router::new().fallback(answer).with_state(service.clone());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

    let settings = OpenAiCompatibleSettings {
        base_url: address.parse().unwrap(),
        api_key: None,
        allow_http: false,
        api,
        context_window: None,
        read_timeout: 30.try_into().unwrap(),
    };
    (service, OpenAiCompatible::connect(settings).await.unwrap())
}

fn recorded(api: Api) -> Value {
    let name = match api {
        Api::Chat => "chat.json",
        Api::Responses => "responses.json",
    };
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

async fn opened(api: Api) {
    let recorded = recorded(api);
    let replies = match api {
        Api::Chat => chat_replies(),
        Api::Responses => responses_replies(),
    };
    let (service, provider) = start(api, replies.into_iter().skip(2).collect()).await;

    let mut messages = provider.open_session(&recorded["session"]).unwrap().messages;
    messages.push(Arc::new(Message::user("And tomorrow?")));
    ask(&provider, &messages).await;

    assert_eq!(service.requests.lock().unwrap()[0], recorded["request"]);
}

async fn continued(api: Api, replies: Vec<String>) {
    let (service, provider) = start(api, replies).await;
    let saved = |messages: &Vec<Arc<Message>>| {
        let session = Session { messages: messages.clone(), summarized: false };
        provider.open_session(&json!(session)).unwrap().messages
    };
    let image = json!({"type": "image", "data": {"type": "base64", "value": PIXEL}, "media_type": "png"});

    let mut messages = vec![message(json!({"role": "user", "content": [
        {"type": "text", "text": "Will it rain here?"},
        image,
    ]}))];
    messages.push(Arc::new(ask(&provider, &messages).await.message()));
    messages.push(results(&messages[1]));
    messages = saved(&messages);
    messages.push(Arc::new(ask(&provider, &messages).await.message()));
    messages = saved(&messages);
    messages.push(Arc::new(Message::user("And tomorrow?")));
    ask(&provider, &messages).await;

    assert_eq!(service.requests.lock().unwrap()[2], recorded(api)["request"]);
}

fn results(reply: &Arc<Message>) -> Arc<Message> {
    let reply = json!(reply);
    let calls = reply["content"].as_array().unwrap().iter().filter(|block| block["type"] == "toolcall");
    let answer = |call: &Value| {
        json!({
            "type": "toolresult",
            "call": call["id"],
            "name": call["name"],
            "content": [
                {"type": "json", "value": {"rain": 0.5, "at": [1, 2.0]}},
                {"type": "text", "text": "Likely"},
            ],
            "is_error": !call["invalid_arguments"].is_null(),
        })
    };
    let mut content: Vec<Value> = calls.map(answer).collect();
    content.push(json!({"type": "text", "text": "Hurry"}));

    message(json!({"role": "user", "content": content}))
}

#[tokio::test]
async fn a_chat_from_the_earlier_format_is_sent_as_it_was() {
    opened(Api::Chat).await;
}

#[tokio::test]
async fn responses_from_the_earlier_format_are_sent_as_they_were() {
    opened(Api::Responses).await;
}

#[tokio::test]
async fn a_chat_is_sent_back_as_it_was_after_every_save() {
    continued(Api::Chat, chat_replies()).await;
}

#[tokio::test]
async fn responses_are_sent_back_as_they_were_after_every_save() {
    continued(Api::Responses, responses_replies()).await;
}
