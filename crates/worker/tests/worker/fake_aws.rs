use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use aws_config::{BehaviorVersion, Region, SdkConfig};
use aws_sdk_bedrockruntime::config::{Credentials, SharedCredentialsProvider};
use aws_smithy_eventstream::frame::write_message_to;
use aws_smithy_types::event_stream::{Header, HeaderValue, Message};
use axum::extract::State;
use axum::http::StatusCode;
use axum::http::header::CONTENT_TYPE;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::process::Command;

use crate::fakes::listen;

const SANDBOX_FOLDER: &str = "/opt/amazon/genesis1p-tools/var";

pub struct Records {
    pub replies: VecDeque<(StatusCode, Value)>,
    pub requests: Vec<Value>,
    pub started: usize,
    pub stopped: usize,
    pub gone: bool,
    folder: TempDir,
}

#[derive(Clone)]
pub struct FakeAws {
    url: String,
    records: Arc<Mutex<Records>>,
}

impl FakeAws {
    pub async fn start() -> Self {
        let records = Arc::new(Mutex::new(Records {
            replies: VecDeque::new(),
            requests: Vec::new(),
            started: 0,
            stopped: 0,
            gone: false,
            folder: tempfile::tempdir().unwrap(),
        }));
        let router = Router::new()
            .route("/model/{model}/converse", post(converse))
            .route("/code-interpreters/{identifier}/sessions/start", put(start))
            .route("/code-interpreters/{identifier}/sessions/stop", put(stop))
            .route("/code-interpreters/{identifier}/sessions/get", get(session))
            .route("/code-interpreters/{identifier}/tools/invoke", post(execute))
            .with_state(records.clone());

        Self {
            url: listen(router).await,
            records,
        }
    }

    pub fn configuration(&self) -> SdkConfig {
        configuration(&self.url)
    }

    pub fn records(&self) -> MutexGuard<'_, Records> {
        self.records.lock().unwrap()
    }

    pub fn folder(&self) -> PathBuf {
        self.records().folder.path().to_owned()
    }

    pub fn says(&self, text: &str) {
        self.replies(json!([{"text": text}]), "end_turn");
    }

    pub fn calls(&self, name: &str, call: &str, input: Value) {
        let content = json!([{"toolUse": {"toolUseId": call, "name": name, "input": input}}]);
        self.replies(content, "tool_use");
    }

    pub fn replies(&self, content: Value, stop: &str) {
        let reply = json!({
            "output": {"message": {"role": "assistant", "content": content}},
            "stopReason": stop,
            "usage": {
                "inputTokens": 30,
                "outputTokens": 20,
                "totalTokens": 120,
                "cacheReadInputTokens": 60,
                "cacheWriteInputTokens": 10,
            },
            "metrics": {"latencyMs": 1},
        });
        self.records().replies.push_back((StatusCode::OK, reply));
    }

    pub fn refuses(&self, status: StatusCode, message: &str) {
        self.records()
            .replies
            .push_back((status, json!({"message": message})));
    }
}

pub fn configuration(url: &str) -> SdkConfig {
    let credentials = Credentials::new("fake", "fake", None, None, "tests");

    SdkConfig::builder()
        .behavior_version(BehaviorVersion::latest())
        .region(Region::new("eu-west-1"))
        .credentials_provider(SharedCredentialsProvider::new(credentials))
        .endpoint_url(url)
        .build()
}

type Shared = State<Arc<Mutex<Records>>>;

async fn converse(State(records): Shared, Json(request): Json<Value>) -> Response {
    let mut records = records.lock().unwrap();
    records.requests.push(request);

    let (status, reply) = records.replies.pop_front().expect("an unexpected model request");
    (status, Json(reply)).into_response()
}

async fn start(State(records): Shared) -> Json<Value> {
    records.lock().unwrap().started += 1;

    Json(json!({
        "codeInterpreterIdentifier": "aws.codeinterpreter.v1",
        "sessionId": "sandbox-1",
        "createdAt": "2026-01-01T00:00:00Z",
    }))
}

async fn stop(State(records): Shared) -> Json<Value> {
    records.lock().unwrap().stopped += 1;

    Json(json!({
        "codeInterpreterIdentifier": "aws.codeinterpreter.v1",
        "sessionId": "sandbox-1",
        "lastUpdatedAt": "2026-01-01T00:00:00Z",
    }))
}

async fn session(State(records): Shared) -> Json<Value> {
    let status = if records.lock().unwrap().gone {
        "TERMINATED"
    } else {
        "READY"
    };

    Json(json!({
        "codeInterpreterIdentifier": "aws.codeinterpreter.v1",
        "sessionId": "sandbox-1",
        "createdAt": "2026-01-01T00:00:00Z",
        "status": status,
    }))
}

async fn execute(State(records): Shared, Json(request): Json<Value>) -> Response {
    let (folder, gone) = {
        let records = records.lock().unwrap();
        (records.folder.path().to_owned(), records.gone)
    };
    if gone {
        let headers = [("x-amzn-errortype", "ResourceNotFoundException")];
        return (StatusCode::NOT_FOUND, headers, Json(json!({"message": "gone"}))).into_response();
    }

    let command = request["arguments"]["command"]
        .as_str()
        .unwrap()
        .replace(SANDBOX_FOLDER, folder.to_str().unwrap());
    let output = Command::new("sh")
        .arg("-c")
        .arg(command)
        .current_dir(&folder)
        .env("TMPDIR", &folder)
        .output()
        .await
        .unwrap();

    let result = json!({
        "content": [],
        "structuredContent": {"stdout": String::from_utf8_lossy(&output.stdout), "stderr": "", "exitCode": 0},
    });
    let mut frame = Vec::new();
    write_message_to(&event(&result), &mut frame).unwrap();
    ([(CONTENT_TYPE, "application/vnd.amazon.eventstream")], frame).into_response()
}

fn event(result: &Value) -> Message {
    let header =
        |name: &'static str, value: &'static str| Header::new(name, HeaderValue::String(value.into()));

    Message::new(result.to_string())
        .add_header(header(":message-type", "event"))
        .add_header(header(":event-type", "result"))
        .add_header(header(":content-type", "application/json"))
}
