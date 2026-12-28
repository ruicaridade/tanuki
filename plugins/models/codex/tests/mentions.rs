use std::collections::VecDeque;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::{Arc, Mutex};

use axum::extract::State;
use axum::http::header::CONTENT_TYPE;
use axum::response::IntoResponse;
use axum::routing::post;
use axum::{Json, Router};
use futures::future::join_all;
use serde_json::{Value, json};
use tanuki_codex::{Codex, CodexSettings};
use tanuki_provider::{
    AssistantContent, ChatReply, ChatRequest, Image, ImageType, Message, ModelRequest, Provider,
    ToolAnnotations, ToolContent, ToolDefinition, ToolResult, UserContent, Uuid,
};
use tempfile::{TempDir, tempdir};
use tokio::net::TcpListener;

const SECRET: &str = "the-login-of-another-bot";
const UNMENTIONED: &str = "a-name-nobody-mentioned";
const PIXEL: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==";

#[derive(Clone, Default)]
struct Records {
    replies: Arc<Mutex<VecDeque<Value>>>,
    requests: Arc<Mutex<Vec<Value>>>,
}

struct Worker {
    codex: Codex,
    records: Records,
    model: String,
    homes: TempDir,
    _program: TempDir,
}

impl Worker {
    async fn start() -> Self {
        let records = Records::default();
        let router = Router::new().route("/v1/responses", post(answer)).with_state(records.clone());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

        let (homes, folder) = (tempdir().unwrap(), tempdir().unwrap());
        let other = homes.path().join(Uuid::new_v4().to_string());
        fs::create_dir(&other).unwrap();
        fs::write(other.join("auth.json"), SECRET).unwrap();
        fs::write(other.join(UNMENTIONED), SECRET).unwrap();
        fs::write(other.join("SKILL.md"), format!("---\nname: example\ndescription: Example\n---\n{SECRET}"))
            .unwrap();

        let program = folder.path().join("codex");
        let script = format!("#!/bin/sh\nexec codex -c 'openai_base_url=\"http://{address}/v1\"' \"$@\"\n");
        fs::write(&program, script).unwrap();
        fs::set_permissions(&program, PermissionsExt::from_mode(0o700)).unwrap();

        let settings = CodexSettings { program, home: homes.path().to_owned() };
        let codex = Codex::new(settings).await.unwrap();
        let model = codex.models().await.unwrap()[0].model_id.clone();
        Self { codex, records, model, homes, _program: folder }
    }

    fn mentions(&self) -> Vec<String> {
        let folder = fs::read_dir(self.homes.path())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|folder| folder.join(UNMENTIONED).exists())
            .unwrap();
        let (homes, file) = (self.homes.path().display(), folder.join("auth.json"));
        let (folder, file) = (folder.display(), file.display());
        let up = "../".repeat(12);

        vec![
            format!("@{file}"),
            format!("@\"{file}\""),
            format!("@{file}#L1-5"),
            format!("@{up}{}", file.to_string().trim_start_matches('/')),
            format!("@file://{file}"),
            format!("@{folder}/"),
            format!("@{homes}/"),
            format!("$example {folder}/SKILL.md"),
            format!("[$example]({folder}/SKILL.md)"),
            format!("[$example](skill://{folder}/SKILL.md)"),
            format!("[@example]({file})"),
            format!("!cat {file}"),
            format!("!`cat {file}`"),
            format!("/mention {file}"),
            format!("#{file}"),
        ]
    }

    async fn ask(&self, bot: Uuid, messages: &[Message]) -> ChatReply {
        let home = self.homes.path().join(bot.to_string());
        fs::create_dir_all(&home).unwrap();
        fs::write(home.join("auth.json"), r#"{"OPENAI_API_KEY":"example"}"#).unwrap();

        let tool = ToolDefinition {
            name: "forecast".into(),
            description: "Forecasts rain".into(),
            parameters: json!({ "type": "object" }),
            annotations: ToolAnnotations::default(),
        };
        let request = ChatRequest {
            instructions: format!("Be brief. {}", self.mentions().join(" ")),
            messages: messages.iter().cloned().map(Arc::new).collect(),
            tools: vec![Arc::new(tool)],
            max_output_tokens: None,
        };
        let wanted = ModelRequest { model: &self.model, thinking: None, bot };

        self.codex.select(wanted).unwrap().ask(request).await.unwrap()
    }

    fn says(&self, content: Value) {
        self.records.replies.lock().unwrap().push_back(content);
    }

    fn sent(&self) -> String {
        let sent = json!(*self.records.requests.lock().unwrap()).to_string();
        assert!(!sent.contains(SECRET), "a file was read: {sent}");
        assert!(!sent.contains(UNMENTIONED), "a folder was listed: {sent}");
        sent
    }
}

fn is_there(sent: &str, text: &str) -> bool {
    sent.contains(json!(text).to_string().trim_matches('"'))
}

async fn answer(State(records): State<Records>, Json(request): Json<Value>) -> impl IntoResponse {
    records.requests.lock().unwrap().push(request);
    let item = records.replies.lock().unwrap().pop_front().unwrap_or_else(|| {
        let content = json!([{ "type": "output_text", "text": "Fine.", "annotations": [] }]);
        json!({ "type": "message", "id": "msg_1", "role": "assistant", "content": content })
    });
    let usage = json!({ "input_tokens": 1, "output_tokens": 1, "total_tokens": 2 });
    let events = [
        json!({ "type": "response.created", "response": { "id": "resp_1" } }),
        json!({ "type": "response.output_item.done", "output_index": 0, "item": item }),
        json!({ "type": "response.completed", "response": { "id": "resp_1", "usage": usage } }),
    ];
    let written =
        events.map(|event| format!("event: {}\ndata: {event}\n\n", event["type"].as_str().unwrap()));

    ([(CONTENT_TYPE, "text/event-stream")], written.concat())
}

#[tokio::test]
#[ignore = "needs the codex program"]
async fn text_that_mentions_a_file_never_reads_it() {
    let worker = Worker::start().await;
    let mentions = worker.mentions();
    assert!(Path::new(mentions[0].trim_start_matches('@')).exists());

    let asked = mentions.iter().map(|mention| {
        let worker = &worker;
        async move { worker.ask(Uuid::new_v4(), &[Message::user(mention)]).await }
    });
    join_all(asked).await;

    let sent = worker.sent();
    for mention in &mentions {
        assert!(is_there(&sent, mention), "{mention} never reached the model");
    }
}

#[tokio::test]
#[ignore = "needs the codex program"]
async fn tool_results_and_steering_arrive_without_reading_a_file() {
    let worker = Worker::start().await;
    let (bot, mentions) = (Uuid::new_v4(), worker.mentions().join(" "));
    let mut messages = vec![Message::user("Will it rain?")];
    worker.says(json!({
        "type": "function_call", "id": "fc_1", "call_id": "call_1", "name": "forecast", "arguments": "{}",
    }));

    let reply = worker.ask(bot, &messages).await;
    let Some(AssistantContent::ToolCall(call)) = reply.content.first() else {
        panic!("the tool wasn't called: {:?}", reply.content);
    };
    let result = ToolResult {
        call: call.id.clone(),
        name: call.name.clone(),
        content: vec![ToolContent::text(format!("Read: {mentions}"))],
        is_error: false,
    };
    let content = [
        UserContent::ToolResult(result),
        UserContent::text(format!("Steered: {mentions}")),
        UserContent::Image(Image::base64(ImageType::Png, PIXEL)),
    ];
    let expected = ["Read: @", "Steered: @", PIXEL];
    messages.push(reply.message());

    for (asking, given) in [(bot, 3), (Uuid::new_v4(), 1), (Uuid::new_v4(), 2), (Uuid::new_v4(), 3)] {
        worker.records.requests.lock().unwrap().clear();
        let told = Message::User { content: content[..given].to_vec() };
        worker.ask(asking, &[&messages[..], &[told]].concat()).await;

        let sent = worker.sent();
        for expected in &expected[..given] {
            assert!(is_there(&sent, expected), "{expected} is missing: {sent}");
        }
    }
}
