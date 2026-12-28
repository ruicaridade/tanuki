use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use axum::body::Bytes;
use axum::http::{StatusCode, Uri};
use axum::{Json, Router, serve};
use chrono::Utc;
use reqwest::{Client, Response};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tanuki_plugin::protocol::{
    BatchConfirmation, CoreAccess, HookAnswer, HookCall, ListenRequest, ListenerMessage, PluginBot,
    PluginEvent, PluginFailure, PluginOccurrence, PluginUser, WebAnswer, WebRequest,
};
use tanuki_plugin::{Plugin, router};
use tokio::net::TcpListener;
use uuid::Uuid;

pub const PUBLIC_URL: &str = "https://tanuki.example.org";
const SEALED: &str = "sealed:";

type Answer = dyn Fn(&Value) -> (StatusCode, Value) + Send + Sync;

pub struct StandIn {
    pub address: String,
    answers: Mutex<HashMap<String, Arc<Answer>>>,
    requests: Mutex<Vec<(String, Value)>>,
}

impl StandIn {
    pub async fn open() -> Arc<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let service = Arc::new(Self { address, answers: Mutex::default(), requests: Mutex::default() });

        let answering = service.clone();
        let router = Router::new().fallback(async move |uri: Uri, body: Bytes| {
            let body = serde_json::from_slice(&body).unwrap_or_default();
            let (status, answer) = answering.receive(uri.path().trim_start_matches('/'), body);
            (status, Json(answer))
        });
        tokio::spawn(async move { serve(listener, router).await.unwrap() });
        service
    }

    pub fn answer(&self, path: &str, body: Value) {
        self.respond(path, move |_| (StatusCode::OK, body.clone()));
    }

    pub fn go_down(&self, path: &str) {
        self.respond(path, |_| (StatusCode::BAD_GATEWAY, json!({})));
    }

    pub fn respond(
        &self,
        path: &str,
        answer: impl Fn(&Value) -> (StatusCode, Value) + Send + Sync + 'static,
    ) {
        self.answers.lock().unwrap().insert(path.to_owned(), Arc::new(answer));
    }

    pub fn requests(&self, path: &str) -> Vec<Value> {
        let requests = self.requests.lock().unwrap();
        requests.iter().filter(|(asked, _)| asked == path).map(|(_, body)| body.clone()).collect()
    }

    pub fn paths(&self) -> Vec<String> {
        self.requests.lock().unwrap().iter().map(|(path, _)| path.clone()).collect()
    }

    fn receive(&self, path: &str, body: Value) -> (StatusCode, Value) {
        let answer = self.answers.lock().unwrap().get(path).cloned();
        let answered = answer.map(|answer| answer(&body));
        self.requests.lock().unwrap().push((path.to_owned(), body));
        answered
            .unwrap_or_else(|| (StatusCode::NOT_FOUND, json!({ "message": format!("no answer to {path}") })))
    }
}

#[derive(Clone)]
pub struct Program {
    pub core: Arc<StandIn>,
    address: String,
    client: Client,
}

impl Program {
    pub async fn start(plugin: impl Plugin) -> Self {
        let core = StandIn::open().await;
        core.answer("plugin-api/events/emit", Value::Null);
        core.respond("plugin-api/secrets/seal", |asked| {
            (StatusCode::OK, sealed(asked["value"].as_str().unwrap()).into())
        });
        core.respond("plugin-api/secrets/open", |asked| {
            match asked["sealed"].as_str().unwrap().strip_prefix(SEALED) {
                Some(value) => (StatusCode::OK, value.into()),
                None => {
                    let failure = json!({ "message": "unreadable", "permanent": true, "unwritten": true });
                    (StatusCode::UNPROCESSABLE_ENTITY, failure)
                }
            }
        });

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { serve(listener, router(plugin)).await.unwrap() });
        Self { core, address, client: Client::new() }
    }

    pub fn access(&self) -> CoreAccess {
        CoreAccess {
            url: self.core.address.clone(),
            token: "token".to_owned(),
            public_url: PUBLIC_URL.to_owned(),
            turn_timeout_seconds: 60,
        }
    }

    pub fn web_request(&self, method: &str, route: &str) -> WebRequest {
        WebRequest {
            method: method.to_owned(),
            path: route.to_owned(),
            route: Some(route.to_owned()),
            parameters: BTreeMap::new(),
            query: String::new(),
            headers: Vec::new(),
            body_base64: String::new(),
            user: None,
            bot: None,
            core: self.access(),
        }
    }

    pub async fn request(&self, request: &WebRequest) -> WebAnswer {
        self.ask("request", request).await.unwrap()
    }

    pub async fn receive(&self, request: &WebRequest) -> WebAnswer {
        self.ask("receive", request).await.unwrap()
    }

    pub async fn hook(&self, hook: &str, event: PluginEvent) -> Result<Vec<PluginEvent>, PluginFailure> {
        let call = HookCall {
            hook: hook.to_owned(),
            event: occurrence(event),
            operation_id: Uuid::now_v7(),
            attempt: 1,
            final_attempt: false,
            core: self.access(),
        };
        self.ask::<HookAnswer>("hook", &call).await.map(|answer| answer.events)
    }

    pub async fn ask<T: DeserializeOwned>(
        &self,
        question: &str,
        body: &impl Serialize,
    ) -> Result<T, PluginFailure> {
        let request = self.client.post(format!("{}/{question}", self.address)).json(body);
        let response = request.send().await.unwrap();

        match response.status() {
            StatusCode::OK => Ok(response.json().await.unwrap()),
            StatusCode::UNPROCESSABLE_ENTITY => Err(response.json().await.unwrap()),
            status => panic!("the plugin answered {question} with {status}"),
        }
    }

    pub async fn listen(&self) -> OpenListener {
        let listener_id = Uuid::now_v7();
        let request = ListenRequest { listener_id, core: self.access() };
        let sent = self.client.post(format!("{}/listen", self.address)).json(&request).send().await;
        OpenListener { program: self.clone(), listener_id, response: sent.unwrap(), received: Vec::new() }
    }

    pub fn emitted(&self) -> Vec<PluginEvent> {
        let requests = self.core.requests("plugin-api/events/emit").into_iter();
        requests.flat_map(|asked| serde_json::from_value::<HookAnswer>(asked).unwrap().events).collect()
    }
}

pub struct OpenListener {
    program: Program,
    listener_id: Uuid,
    response: Response,
    received: Vec<u8>,
}

impl OpenListener {
    pub async fn batch(&mut self) -> (u64, Vec<PluginEvent>) {
        loop {
            match self.message().await {
                ListenerMessage::Alive => {}
                ListenerMessage::Batch { id, events } => return (id, events),
                ListenerMessage::Failed { failure } => panic!("the plugin can't listen: {}", failure.message),
            }
        }
    }

    pub async fn confirm(&self, batch_id: u64) {
        self.answer(batch_id, None).await;
    }

    pub async fn refuse(&self, batch_id: u64) {
        let failure = PluginFailure { permanent: true, unwritten: true, message: "refused".to_owned() };
        self.answer(batch_id, Some(failure)).await;
    }

    async fn answer(&self, batch_id: u64, refused: Option<PluginFailure>) {
        let confirmation = BatchConfirmation { listener_id: self.listener_id, batch_id, refused };
        self.program.ask::<Value>("listen/confirm", &confirmation).await.unwrap();
    }

    async fn message(&mut self) -> ListenerMessage {
        loop {
            if let Some(end) = self.received.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = self.received.drain(..=end).collect();
                return serde_json::from_slice(&line).unwrap();
            }

            let part = self.response.chunk().await.unwrap().expect("the plugin stopped listening");
            self.received.extend_from_slice(&part);
        }
    }
}

pub fn sealed(value: &str) -> String {
    format!("{SEALED}{value}")
}

pub fn occurrence(event: PluginEvent) -> PluginOccurrence {
    PluginOccurrence {
        id: Uuid::now_v7(),
        event_type: event.event_type,
        key: event.key,
        occurred_at: Utc::now(),
        causation_id: None,
        correlation_id: None,
        subscription_ids: event.subscription_ids,
        data: event.data,
    }
}

pub fn plugin_bot(name: &str) -> PluginBot {
    PluginBot { id: Uuid::now_v7(), name: name.to_owned(), display_name: name.to_owned(), avatar_url: None }
}

pub fn admin() -> PluginUser {
    PluginUser { id: Uuid::now_v7(), email: "admin@example.org".to_owned(), admin: true }
}
