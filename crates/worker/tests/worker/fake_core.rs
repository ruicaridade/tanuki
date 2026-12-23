use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use reqwest::Client;
use serde_json::{Value, json};
use tanuki_protocol::{
    Assignment, CALL_ID_META, FileOutcome, FileRequest, HarnessResult, Progress, Receipt, Registration,
    RuntimeEvent, TurnUsage,
};
use tanuki_worker::channel::Channel;
use uuid::Uuid;

use crate::fakes::{LEASE, TOKEN, TOOLS_TOKEN, listen};

const PHOTO: &str =
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
const POLL: Duration = Duration::from_millis(10);

#[derive(Default)]
pub struct Records {
    pub assignments: VecDeque<Assignment>,
    pub registrations: Vec<Registration>,
    pub events: Vec<Progress>,
    pub steering: VecDeque<Vec<String>>,
    pub calls: Vec<Call>,
    pub requested_files: VecDeque<FileRequest>,
    pub files: HashMap<Uuid, Vec<u8>>,
    pub file_outcomes: Vec<FileOutcome>,
    pub refuses_calls: bool,
    pub loses_calls: bool,
    answered: HashMap<String, Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub name: String,
    pub identifier: Option<String>,
    pub arguments: Value,
}

#[derive(Clone)]
pub struct FakeCore {
    pub url: String,
    records: Arc<Mutex<Records>>,
}

impl FakeCore {
    pub async fn start() -> Self {
        let records = Arc::new(Mutex::new(Records::default()));
        let execution = Router::new()
            .route("/events", post(event))
            .route("/files", post(next_file))
            .route("/files/{identifier}", get(download).put(upload))
            .route("/mcp", post(tools));
        let router = Router::new()
            .route("/plugins/{runtime}/claim", post(claim))
            .nest("/plugins/{runtime}/{execution}", execution)
            .with_state(records.clone());

        Self { url: listen(router).await, records }
    }

    pub fn channel(&self, assignment: Assignment) -> Channel {
        let endpoint = format!("{}/plugins/{}", self.url, assignment.runtime);
        Channel::new(Client::new(), &endpoint, assignment, 0)
    }

    pub fn records(&self) -> MutexGuard<'_, Records> {
        self.records.lock().unwrap()
    }

    pub fn steer(&self, texts: &[&str]) {
        let texts = texts.iter().map(|text| (*text).to_owned()).collect();
        self.records().steering.push_back(texts);
    }

    #[cfg(feature = "bedrock")]
    pub fn checkpoints(&self) -> Vec<Value> {
        let state = |event: &Progress| match event {
            Progress::Checkpoint(state) => Some(state.clone()),
            _ => None,
        };
        self.records().events.iter().filter_map(state).collect()
    }

    pub fn usage(&self) -> Vec<TurnUsage> {
        let usage = |event: &Progress| match event {
            Progress::UsageUpdated(usage) => Some(*usage),
            _ => None,
        };
        self.records().events.iter().filter_map(usage).collect()
    }

    pub fn result(&self) -> Option<HarnessResult> {
        match self.records().events.last()? {
            Progress::Completed(result) => Some(result.clone()),
            _ => None,
        }
    }

    pub fn has(&self, event: &Progress) -> bool {
        self.records().events.contains(event)
    }
}

type Shared = State<Arc<Mutex<Records>>>;

fn authorized(headers: &HeaderMap, secret: &str) -> bool {
    let expected = format!("Bearer {secret}");
    headers.get("authorization").is_some_and(|value| value == expected.as_str())
        && !headers.contains_key("origin")
}

async fn claim(State(records): Shared, headers: HeaderMap, Json(body): Json<Registration>) -> Response {
    if !authorized(&headers, TOKEN) {
        return StatusCode::UNAUTHORIZED.into_response();
    }

    let assignment = {
        let mut records = records.lock().unwrap();
        records.registrations.push(body);
        records.assignments.pop_front()
    };
    match assignment {
        Some(assignment) => Json(assignment).into_response(),
        None => {
            tokio::time::sleep(POLL).await;
            StatusCode::NO_CONTENT.into_response()
        }
    }
}

async fn event(State(records): Shared, headers: HeaderMap, Json(event): Json<RuntimeEvent>) -> Response {
    if !authorized(&headers, LEASE) {
        return StatusCode::UNAUTHORIZED.into_response();
    }

    let mut records = records.lock().unwrap();
    if event.sequence != records.events.len() as u64 + 1 {
        return StatusCode::CONFLICT.into_response();
    }

    let mut receipt = Receipt::new(event.sequence);
    match event.progress {
        Progress::Steer => receipt.steering = records.steering.pop_front().unwrap_or_default(),
        Progress::Ready => receipt.instructions = Some("Share files with `share_file`.".to_owned()),
        _ => {}
    }
    records.events.push(event.progress);
    Json(receipt).into_response()
}

async fn next_file(State(records): Shared, headers: HeaderMap, body: Bytes) -> Response {
    if !authorized(&headers, LEASE) {
        return StatusCode::UNAUTHORIZED.into_response();
    }

    let request = {
        let mut records = records.lock().unwrap();
        if !body.is_empty() {
            records.file_outcomes.push(serde_json::from_slice(&body).unwrap());
        }
        records.requested_files.pop_front()
    };
    match request {
        Some(request) => Json(request).into_response(),
        None => {
            tokio::time::sleep(POLL).await;
            StatusCode::NO_CONTENT.into_response()
        }
    }
}

async fn download(
    State(records): Shared,
    Path((_, _, identifier)): Path<(String, String, Uuid)>,
) -> Response {
    match records.lock().unwrap().files.get(&identifier) {
        Some(content) => content.clone().into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn upload(
    State(records): Shared,
    Path((_, _, identifier)): Path<(String, String, Uuid)>,
    body: Bytes,
) -> StatusCode {
    records.lock().unwrap().files.insert(identifier, body.to_vec());
    StatusCode::NO_CONTENT
}

async fn tools(State(records): Shared, headers: HeaderMap, Json(message): Json<Value>) -> Response {
    if !authorized(&headers, TOOLS_TOKEN) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let Some(id) = message.get("id") else {
        return StatusCode::ACCEPTED.into_response();
    };

    let mut records = records.lock().unwrap();
    let request = message["params"].clone();
    let earlier = records.answered.insert(id.to_string(), request.clone());
    if earlier.is_some_and(|earlier| earlier != request) {
        return StatusCode::CONFLICT.into_response();
    }

    let result = match message["method"].as_str().unwrap() {
        "initialize" => json!({
            "protocolVersion": request["protocolVersion"],
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "tanuki", "version": "1"},
        }),
        "tools/list" => json!({"tools": [tool("forecast"), tool("broken"), tool("photo")]}),
        "tools/call" => {
            let name = request["name"].as_str().unwrap();
            records.calls.push(Call {
                name: name.to_owned(),
                identifier: request["_meta"][CALL_ID_META].as_str().map(str::to_owned),
                arguments: request["arguments"].clone(),
            });
            if records.loses_calls {
                return StatusCode::BAD_GATEWAY.into_response();
            }
            if records.refuses_calls {
                return refused(id, -32602, "not allowed");
            }
            match name {
                "forecast" => json!({
                    "content": [{"type": "text", "text": "{\"rain\":0.5}"}],
                    "structuredContent": {"rain": 0.5},
                }),
                "photo" => json!({"content": [{"type": "image", "data": PHOTO, "mimeType": "image/png"}]}),
                _ => json!({"content": [{"type": "text", "text": "no such sensor"}], "isError": true}),
            }
        }
        _ => {
            return refused(id, -32601, "Method not found");
        }
    };
    Json(json!({"jsonrpc": "2.0", "id": id, "result": result})).into_response()
}

fn refused(id: &Value, code: i32, message: &str) -> Response {
    let error = json!({"code": code, "message": message});
    Json(json!({"jsonrpc": "2.0", "id": id, "error": error})).into_response()
}

fn tool(name: &str) -> Value {
    json!({
        "name": name,
        "description": format!("The {name} tool"),
        "inputSchema": {"type": "object", "properties": {"city": {"type": "string"}}},
    })
}
