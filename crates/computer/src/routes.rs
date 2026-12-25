use std::collections::BTreeMap;
use std::sync::Arc;

use axum::extract::ws::WebSocketUpgrade;
use axum::extract::{DefaultBodyLimit, Path, Query, Request, State};
use axum::http::StatusCode;
use axum::http::header::AUTHORIZATION;
use axum::middleware::{Next, from_fn_with_state};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use bytes::Bytes;
use rig_core::tool::ToolResult;
use subtle::ConstantTimeEq;
use tanuki_protocol::{
    BrowserAction, BrowserPage, COMPUTER_VERSION, ComputerHealth, FileRead, FileToolCall, FileWrite,
    HealthRead, JOB_HEADER, JobEnd, JobRead, JobStart, JobState, JobStatus, JobWrite,
    LARGEST_BROWSER_MESSAGE, LARGEST_FILE,
};
use uuid::Uuid;

use crate::browser::{Browser, view};
use crate::disk::Disk;
use crate::error::{ComputerError, Result};
use crate::files::Files;
use crate::jobs::Jobs;
use crate::network::Guard;
use crate::skills::Skills;
use crate::tools::FileTools;

const SCHEME: &str = "Bearer ";

pub struct Computer {
    pub browser: Arc<Browser>,
    pub token: String,
    pub guard: Guard,
    pub jobs: Arc<Jobs>,
    pub disk: Arc<Disk>,
    pub files: Files,
    pub tools: FileTools,
    pub skills: Skills,
}

type Here = State<Arc<Computer>>;

pub fn router(computer: Arc<Computer>) -> Router {
    let guarded = Router::new()
        .route("/jobs", axum::routing::delete(end_turn))
        .route("/jobs/{id}", put(start_job).get(show_job).delete(stop_job))
        .route("/jobs/{id}/output", get(read_job))
        .route("/jobs/{id}/input", post(write_job))
        .route("/tools/{name}", post(call_tool))
        .route("/files", get(read_file).put(write_file))
        .route("/browser", post(use_browser))
        .route("/browser/view", get(view_browser))
        .route("/skills/{digest}", get(find_skills).put(unpack_skills))
        .layer(DefaultBodyLimit::max(LARGEST_FILE))
        .layer(from_fn_with_state(computer.clone(), check_network));

    Router::new()
        .route("/health", get(health))
        .merge(guarded)
        .layer(from_fn_with_state(computer.clone(), check_token))
        .with_state(computer)
}

async fn check_token(State(computer): Here, request: Request, next: Next) -> Result<Response> {
    let given = request.headers().get(AUTHORIZATION).and_then(|value| value.to_str().ok());
    let token = given.and_then(|value| value.strip_prefix(SCHEME)).unwrap_or_default();

    if !bool::from(token.as_bytes().ct_eq(computer.token.as_bytes())) {
        return Err(ComputerError::Token);
    }

    Ok(next.run(request).await)
}

async fn check_network(State(computer): Here, request: Request, next: Next) -> Result<Response> {
    computer.guard.check()?;
    Ok(next.run(request).await)
}

async fn health(State(computer): Here, Query(wanted): Query<HealthRead>) -> Json<ComputerHealth> {
    let census = computer.jobs.census();

    Json(ComputerHealth {
        version: COMPUTER_VERSION,
        ready: computer.guard.check().is_ok(),
        reachable: computer.guard.reachable(),
        attended: census.attended,
        background: census.background,
        idle_seconds: computer.jobs.idle().as_secs(),
        disk: computer.disk.measure(wanted.measure).await,
    })
}

async fn start_job(
    State(computer): Here,
    Path(id): Path<Uuid>,
    Json(start): Json<JobStart>,
) -> Result<Json<JobStatus>> {
    Ok(Json(computer.jobs.start(id, start)?))
}

async fn show_job(State(computer): Here, Path(id): Path<Uuid>) -> Result<Json<JobStatus>> {
    Ok(Json(computer.jobs.find(id)?.status()))
}

async fn read_job(
    State(computer): Here,
    Path(id): Path<Uuid>,
    Query(wanted): Query<JobRead>,
) -> Result<Response> {
    let (status, content) = computer.jobs.find(id)?.read(&wanted).await?;
    let status = serde_json::to_string(&status).map_err(std::io::Error::from)?;

    Ok(([(JOB_HEADER, status)], content).into_response())
}

async fn write_job(
    State(computer): Here,
    Path(id): Path<Uuid>,
    Query(target): Query<JobWrite>,
    content: Bytes,
) -> Result<StatusCode> {
    computer.jobs.find(id)?.write(&target, content).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn stop_job(State(computer): Here, Path(id): Path<Uuid>) -> Result<StatusCode> {
    computer.jobs.find(id)?.stop(JobState::Stopped);
    Ok(StatusCode::NO_CONTENT)
}

async fn end_turn(State(computer): Here, Query(end): Query<JobEnd>) -> StatusCode {
    computer.jobs.end_turn(end.turn);
    StatusCode::NO_CONTENT
}

async fn call_tool(
    State(computer): Here,
    Path(name): Path<String>,
    Json(call): Json<FileToolCall>,
) -> Result<Json<ToolResult>> {
    computer.jobs.touch();
    Ok(Json(computer.tools.call(&name, call).await?))
}

async fn use_browser(State(computer): Here, Json(action): Json<BrowserAction>) -> Result<Json<BrowserPage>> {
    computer.jobs.touch();
    Ok(Json(computer.browser.act(action).await?))
}

async fn view_browser(State(computer): Here, upgrade: WebSocketUpgrade) -> Response {
    let upgrade = upgrade.max_message_size(LARGEST_BROWSER_MESSAGE);
    upgrade.on_upgrade(move |socket| view(computer.browser.clone(), socket))
}

async fn read_file(State(computer): Here, Query(wanted): Query<FileRead>) -> Result<Bytes> {
    computer.jobs.touch();
    let limit = wanted.limit.min(LARGEST_FILE);
    computer.files.read(FileRead { limit, ..wanted }).await
}

async fn write_file(
    State(computer): Here,
    Query(target): Query<FileWrite>,
    content: Bytes,
) -> Result<StatusCode> {
    computer.jobs.touch();
    computer.files.write(target, content).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn find_skills(State(computer): Here, Path(digest): Path<String>) -> Result<StatusCode> {
    if computer.skills.has(&digest)? { Ok(StatusCode::NO_CONTENT) } else { Err(ComputerError::Missing) }
}

async fn unpack_skills(
    State(computer): Here,
    Path(digest): Path<String>,
    Json(bundle): Json<BTreeMap<String, String>>,
) -> Result<StatusCode> {
    computer.skills.unpack(&digest, bundle).await?;
    Ok(StatusCode::NO_CONTENT)
}
