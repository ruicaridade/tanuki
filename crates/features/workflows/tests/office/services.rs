use std::sync::{Arc, Mutex};

use serde_json::{Value, json};
use tanuki::axum::extract::{Path, State};
use tanuki::axum::http::header::{HOST, LOCATION};
use tanuki::axum::http::{HeaderMap, StatusCode};
use tanuki::axum::response::IntoResponse;
use tanuki::axum::routing::{get, post, put};
use tanuki::axum::{Json, Router};
use tanuki_github::{Github, GithubSettings};
use tanuki_google_drive::GoogleDrive;
use tanuki_linear::Linear;

pub const DOCUMENT: &str = "https://docs.google.com/document/d/doc/edit";
pub const ISSUE: &str = "https://linear.app/acme/issue/ENG-12";
pub const PULL_REQUEST: &str = "https://github.com/acme/tools/pull/42";

#[derive(Clone, Default)]
pub struct Posted {
    pub comments: Arc<Mutex<Vec<String>>>,
    pub documents: Arc<Mutex<Vec<String>>>,
}

pub fn router(posted: Posted) -> Router {
    let token = || async { Json(json!({ "access_token": "fake", "expires_in": 7200 })) };
    let installations = || async { Json(json!([{ "id": 1, "account": { "login": "acme" } }])) };
    let installed = json!({ "token": "fake", "expires_at": "2099-01-01T00:00:00Z" });

    Router::new()
        .route("/token", post(token))
        .route("/app/installations", get(installations))
        .route("/app/installations/1/access_tokens", post(async || (StatusCode::CREATED, Json(installed))))
        .route("/repos/acme/tools/issues/42/comments", post(comment_on_github))
        .route("/graphql", post(answer_linear))
        .route("/drive/v3/files/{id}", get(find_folder))
        .route("/upload/drive/v3/files", post(start_upload))
        .route("/upload", put(finish_upload))
        .with_state(posted)
}

pub fn github(address: &str) -> Github {
    let settings = json!({ "api_url": address, "mcp_url": null });
    Github::new(serde_json::from_value::<GithubSettings>(settings).unwrap()).unwrap()
}

pub fn google_drive(address: &str) -> GoogleDrive {
    GoogleDrive::new(tanuki_google_drive::Endpoints {
        api: address.to_owned(),
        token: format!("{address}/token"),
        certificates: format!("{address}/certificates"),
        documents: address.to_owned(),
        spreadsheets: address.to_owned(),
        presentations: address.to_owned(),
        workspace_events: address.to_owned(),
        ..tanuki_google_drive::Endpoints::default()
    })
}

pub fn linear(address: &str) -> Linear {
    Linear::at(tanuki_linear::Endpoints {
        grant: format!("{address}/token"),
        graphql: format!("{address}/graphql"),
        mcp: format!("{address}/mcp"),
    })
}

async fn comment_on_github(State(posted): State<Posted>, Json(comment): Json<Value>) -> impl IntoResponse {
    posted.comment("github", &comment["body"]);
    let url = format!("{PULL_REQUEST}#comment");
    (StatusCode::CREATED, Json(json!({ "id": 123, "html_url": url })))
}

async fn answer_linear(State(posted): State<Posted>, Json(request): Json<Value>) -> Json<Value> {
    let variables = &request["variables"];

    if let Some(input) = variables.get("input") {
        posted.comment("linear", &input["body"]);
        let comment = json!({ "id": "lc", "url": format!("{ISSUE}#comment") });
        return Json(json!({ "data": { "commentCreate": { "success": true, "comment": comment } } }));
    }

    let identifier = variables["id"].as_str().unwrap();
    let team = identifier.split('-').next();
    let issue = json!({
        "id": "i1",
        "identifier": identifier,
        "title": "Task",
        "url": ISSUE,
        "team": { "id": "t1", "key": team },
    });
    Json(json!({ "data": { "issue": issue } }))
}

async fn find_folder(Path(id): Path<String>) -> Json<Value> {
    assert_eq!(id, "inbox");
    Json(json!({
        "id": "inbox",
        "name": "Inbox",
        "mimeType": "application/vnd.google-apps.folder",
        "driveId": "shared",
    }))
}

async fn start_upload(State(posted): State<Posted>, headers: HeaderMap, file: String) -> impl IntoResponse {
    let (host, media_type) = (&headers[HOST], &headers["X-Upload-Content-Type"]);
    posted.documents.lock().unwrap().push(format!("{media_type:?} {file}"));
    [(LOCATION, format!("http://{}/upload", host.to_str().unwrap()))]
}

async fn finish_upload(State(posted): State<Posted>, content: String) -> Json<Value> {
    posted.documents.lock().unwrap().last_mut().unwrap().push_str(&content);
    Json(json!({
        "id": "doc",
        "name": "Report",
        "mimeType": "application/vnd.google-apps.document",
        "webViewLink": DOCUMENT,
        "driveId": "shared",
        "parents": ["inbox"],
    }))
}

impl Posted {
    fn comment(&self, service: &str, body: &Value) {
        self.comments.lock().unwrap().push(format!("{service}: {}", body.as_str().unwrap()));
    }
}
