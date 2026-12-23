use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use bytes::Bytes;
use serde::de::DeserializeOwned;
use tanuki::http::{AdminUser, Json, OpenApiRouter, Path, RequestError, StatusCode, read_body, routes};
use tanuki::prelude::*;
use tanuki::protocol::{Receipt, Registration, RuntimeEvent, VERSION};
use tanuki::schema::mcp::McpRequest;

use crate::credential::Credential;
use crate::dispatcher::Dispatcher;
use crate::files::FILE_LIMIT;
use crate::schema::{WorkerDetail, WorkerUpdate};

const MESSAGE_LIMIT: usize = 1024 * 1024;
const EVENT_LIMIT: usize = 32 * 1024 * 1024;

type Workers = State<Arc<Dispatcher>>;

pub fn router(dispatcher: Arc<Dispatcher>) -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(list_workers))
        .routes(routes!(update_worker))
        .route("/claim", post(claim))
        .route("/{execution}/events", post(report_event))
        .route("/{execution}/mcp", post(call_tool))
        .route("/{execution}/files", post(next_file))
        .route("/{execution}/files/{identifier}", get(send_file).put(receive_file))
        .with_state(dispatcher)
}

async fn claim(State(dispatcher): Workers, credential: Credential, body: Body) -> Result<Response> {
    let registration: Registration = read(body, MESSAGE_LIMIT).await?;

    if registration.version != VERSION || registration.models.is_empty() {
        let reason = format!("a worker needs protocol version {VERSION} and at least one model");
        return Err(RequestError::Malformed(reason).into());
    }

    let assignment = dispatcher.claim(&credential, registration).await?;
    Ok(answer(assignment, StatusCode::NO_CONTENT))
}

async fn report_event(
    State(dispatcher): Workers,
    credential: Credential,
    Path(execution): Path<Uuid>,
    body: Body,
) -> Result<Json<Receipt>> {
    let event: RuntimeEvent = read(body, EVENT_LIMIT).await?;

    if let Some(receipt) = dispatcher.finals.find(execution, &credential, &event)? {
        return Ok(Json(receipt));
    }

    Ok(Json(dispatcher.line(execution, &credential)?.report(event).await?))
}

async fn call_tool(
    State(dispatcher): Workers,
    credential: Credential,
    Path(execution): Path<Uuid>,
    body: Body,
) -> Result<Response> {
    let line = dispatcher.line(execution, &credential)?;
    let request: McpRequest = read(body, MESSAGE_LIMIT).await?;
    Ok(answer(line.call(request).await?, StatusCode::ACCEPTED))
}

async fn next_file(
    State(dispatcher): Workers,
    credential: Credential,
    Path(execution): Path<Uuid>,
    body: Body,
) -> Result<Response> {
    let line = dispatcher.line(execution, &credential)?;
    let body = read_body(body, MESSAGE_LIMIT).await?;
    let outcome = if body.is_empty() { None } else { decode(&body)? };
    Ok(answer(line.files.next_request(outcome).await, StatusCode::NO_CONTENT))
}

async fn send_file(
    State(dispatcher): Workers,
    credential: Credential,
    Path((execution, identifier)): Path<(Uuid, Uuid)>,
) -> Result<Bytes> {
    dispatcher.line(execution, &credential)?.files.content(identifier)
}

async fn receive_file(
    State(dispatcher): Workers,
    credential: Credential,
    Path((execution, identifier)): Path<(Uuid, Uuid)>,
    body: Body,
) -> Result<StatusCode> {
    let files = dispatcher.line(execution, &credential)?.files;
    files.expects(identifier)?;
    files.receive(identifier, read_body(body, FILE_LIMIT).await?);
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/workers", responses((status = OK, body = Vec<WorkerDetail>)))]
async fn list_workers(
    State(dispatcher): Workers,
    _admin: AdminUser,
    db: Db,
) -> Result<Json<Vec<WorkerDetail>>> {
    db.commit().await?;
    Ok(Json(dispatcher.list_workers()))
}

#[utoipa::path(
    patch,
    path = "/workers/{identifier}",
    params(("identifier" = Uuid, Path)),
    request_body = WorkerUpdate,
    responses((status = NO_CONTENT))
)]
async fn update_worker(
    State(dispatcher): Workers,
    admin: AdminUser,
    db: Db,
    events: EventSink,
    Path(identifier): Path<Uuid>,
    Json(update): Json<WorkerUpdate>,
) -> Result<StatusCode> {
    dispatcher.check_updatable(identifier)?;

    let updated = WorkerUpdated {
        worker: identifier,
        runtime: Some(dispatcher.settings.name().to_owned()),
        harness: dispatcher.settings.harness.to_string(),
        user_id: admin.id,
        state: update.state.to_string(),
    };
    events.emit(updated).await?;
    db.commit().await?;

    dispatcher.update_worker(identifier, update.state);
    Ok(StatusCode::NO_CONTENT)
}

fn answer<T: serde::Serialize>(found: Option<T>, otherwise: StatusCode) -> Response {
    found.map_or_else(|| otherwise.into_response(), |found| Json(found).into_response())
}

async fn read<T: DeserializeOwned>(body: Body, limit: usize) -> Result<T> {
    decode(&read_body(body, limit).await?)
}

fn decode<T: DeserializeOwned>(body: &Bytes) -> Result<T> {
    Ok(serde_json::from_slice(body).map_err(|error| RequestError::Malformed(error.to_string()))?)
}
