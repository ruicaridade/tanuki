use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard};

use aws_config::{BehaviorVersion, Region, SdkConfig};
use aws_sdk_bedrockruntime::config::{Credentials, SharedCredentialsProvider};
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{Value, json};

use crate::fakes::listen;

pub struct Records {
    pub replies: VecDeque<(StatusCode, Value)>,
    pub requests: Vec<Value>,
}

#[derive(Clone)]
pub struct FakeAws {
    url: String,
    records: Arc<Mutex<Records>>,
}

impl FakeAws {
    pub async fn start() -> Self {
        let records = Arc::new(Mutex::new(Records { replies: VecDeque::new(), requests: Vec::new() }));
        let router =
            Router::new().route("/model/{model}/converse", post(converse)).with_state(records.clone());

        Self { url: listen(router).await, records }
    }

    pub fn configuration(&self) -> SdkConfig {
        configuration(&self.url)
    }

    pub fn records(&self) -> MutexGuard<'_, Records> {
        self.records.lock().unwrap()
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
        self.records().replies.push_back((status, json!({"message": message})));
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
