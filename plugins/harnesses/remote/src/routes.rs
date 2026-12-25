use std::sync::Arc;
use std::time::Duration;

use axum::body::{Body, HttpBody};
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderName};
use axum::response::{IntoResponse, Response};
use axum::routing::{any, post};
use bytes::Bytes;
use serde::de::DeserializeOwned;
use tanuki::http::{
    AdminUser, Json, OpenApiRouter, Path, RequestError, StatusCode, read_body, read_body_within, routes,
};
use tanuki::prelude::*;
use tanuki::protocol::{ComputerReadiness, JOB_HEADER, Receipt, Registration, RuntimeEvent, VERSION};
use tanuki::schema::mcp::McpRequest;
use tanuki::services::{Computer, ComputerRequest};
use tanuki::transfers::{TransferBudget, reserved};

use crate::credential::Credential;
use crate::dispatcher::{Dispatcher, EVENT_LIMIT};
use crate::errors::WorkerError;
use crate::lease::Access;
use crate::schema::{WorkerDetail, WorkerUpdate};

const MESSAGE_LIMIT: usize = 1024 * 1024;
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(120);
const COMPUTER_PATHS: [&str; 3] = ["jobs", "skills", "tools"];

type Workers = State<Arc<Dispatcher>>;

pub fn router(dispatcher: Arc<Dispatcher>) -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(list_workers))
        .routes(routes!(update_worker))
        .route("/claim", post(claim))
        .route("/{execution}/events", post(report_event))
        .route("/{execution}/mcp", post(call_tool))
        .route("/{execution}/computer", post(wake_computer))
        .route("/{execution}/computer/{*path}", any(use_computer))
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
    if !dispatcher.finals.admits(execution, &credential) {
        dispatcher.line(execution, &credential, Access::Worker)?;
    }

    let body = receive(&dispatcher.bodies, body, EVENT_LIMIT).await?;
    let event: RuntimeEvent = decode(&body)?;
    drop(body);

    if let Some(receipt) = dispatcher.finals.find(execution, &credential, &event)? {
        return Ok(Json(receipt));
    }

    Ok(Json(dispatcher.line(execution, &credential, Access::Worker)?.report(event).await?))
}

async fn call_tool(
    State(dispatcher): Workers,
    credential: Credential,
    Path(execution): Path<Uuid>,
    body: Body,
) -> Result<Response> {
    let line = dispatcher.line(execution, &credential, Access::Tools)?;
    let request: McpRequest = read(body, MESSAGE_LIMIT).await?;
    Ok(answer(line.call(request).await?, StatusCode::ACCEPTED))
}

async fn wake_computer(
    State(dispatcher): Workers,
    credential: Credential,
    Path(execution): Path<Uuid>,
) -> Result<Json<ComputerReadiness>> {
    Ok(Json(computer(&dispatcher, execution, &credential)?.wake().await?))
}

async fn use_computer(
    State(dispatcher): Workers,
    credential: Credential,
    Path((execution, path)): Path<(Uuid, String)>,
    request: Request,
) -> Result<Response> {
    let computer = computer(&dispatcher, execution, &credential)?;
    let kind = path.split('/').next().unwrap_or_default();

    if !COMPUTER_PATHS.contains(&kind) || path.contains("..") {
        return Err(WorkerError::NoComputer.into());
    }

    let query = request.uri().query().map(|query| format!("?{query}")).unwrap_or_default();
    let (method, path) = (request.method().clone(), format!("{path}{query}"));
    let body = receive(&dispatcher.bodies, request.into_body(), EVENT_LIMIT).await?;

    let reply = computer.send(ComputerRequest { method, path, body }).await?;
    let job = reply.job.map(|job| (HeaderName::from_static(JOB_HEADER), job));
    Ok((reply.status, HeaderMap::from_iter(job), reply.body).into_response())
}

fn computer(dispatcher: &Dispatcher, execution: Uuid, credential: &Credential) -> Result<Arc<dyn Computer>> {
    let line = dispatcher.line(execution, credential, Access::Worker)?;
    Ok(line.computer.ok_or(WorkerError::NoComputer)?)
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

async fn receive(budget: &TransferBudget, body: Body, limit: usize) -> Result<Bytes> {
    let announced = body.size_hint().upper().and_then(|size| usize::try_from(size).ok());
    let size = announced.unwrap_or(limit).min(limit);
    let reservation = budget.reserve(if size > MESSAGE_LIMIT { size } else { 0 }).await;

    let content = read_body_within(body, size, TRANSFER_TIMEOUT).await?;
    Ok(if content.len() > MESSAGE_LIMIT { reserved(content, reservation) } else { content })
}

async fn read<T: DeserializeOwned>(body: Body, limit: usize) -> Result<T> {
    decode(&read_body(body, limit).await?)
}

fn decode<T: DeserializeOwned>(body: &Bytes) -> Result<T> {
    Ok(serde_json::from_slice(body).map_err(|error| RequestError::Malformed(error.to_string()))?)
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use futures::stream;
    use tokio::time::timeout;

    use super::*;

    #[tokio::test]
    async fn a_body_over_its_limit_is_refused() {
        let budget = TransferBudget::default();

        assert!(receive(&budget, Body::from("hello"), 4).await.is_err());
        assert_eq!(receive(&budget, Body::from("hello"), 5).await.unwrap(), "hello");
    }

    #[tokio::test]
    async fn a_small_body_leaves_room_for_others() {
        let budget = TransferBudget::new(EVENT_LIMIT);
        let unannounced = || Body::from_stream(stream::iter([Ok::<_, Infallible>("hello")]));

        let held = receive(&budget, unannounced(), EVENT_LIMIT).await.unwrap();
        let next = timeout(Duration::from_secs(5), receive(&budget, unannounced(), EVENT_LIMIT)).await;
        assert_eq!((held, next.unwrap().unwrap()), ("hello".into(), "hello".into()));
    }
}
