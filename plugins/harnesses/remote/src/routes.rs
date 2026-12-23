use std::sync::Arc;

use axum::body::{Body, HttpBody};
use axum::extract::State;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use bytes::Bytes;
use serde::de::DeserializeOwned;
use tanuki::http::{AdminUser, Json, OpenApiRouter, Path, RequestError, StatusCode, read_body, routes};
use tanuki::prelude::*;
use tanuki::protocol::{Receipt, Registration, RuntimeEvent, VERSION};
use tanuki::schema::mcp::McpRequest;
use tokio::time::timeout;

use crate::budget::Reservation;
use crate::credential::Credential;
use crate::dispatcher::Dispatcher;
use crate::files::TRANSFER_TIMEOUT;
use crate::lease::Access;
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
    if !dispatcher.finals.admits(execution, &credential) {
        dispatcher.line(execution, &credential, Access::Worker)?;
    }

    let (body, _reservation) = receive(&dispatcher, body, EVENT_LIMIT).await?;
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

async fn next_file(
    State(dispatcher): Workers,
    credential: Credential,
    Path(execution): Path<Uuid>,
    body: Body,
) -> Result<Response> {
    let line = dispatcher.line(execution, &credential, Access::Worker)?;
    let body = read_body(body, MESSAGE_LIMIT).await?;
    let outcome = if body.is_empty() { None } else { decode(&body)? };
    Ok(answer(line.files.next_request(outcome).await, StatusCode::NO_CONTENT))
}

async fn send_file(
    State(dispatcher): Workers,
    credential: Credential,
    Path((execution, identifier)): Path<(Uuid, Uuid)>,
) -> Result<Bytes> {
    dispatcher.line(execution, &credential, Access::Worker)?.files.content(identifier)
}

async fn receive_file(
    State(dispatcher): Workers,
    credential: Credential,
    Path((execution, identifier)): Path<(Uuid, Uuid)>,
    body: Body,
) -> Result<StatusCode> {
    let files = dispatcher.line(execution, &credential, Access::Worker)?.files;
    let limit = files.size_limit(identifier)?;

    let (content, _reservation) = receive(&dispatcher, body, limit).await?;
    files.receive(identifier, content);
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

async fn receive(dispatcher: &Dispatcher, body: Body, limit: usize) -> Result<(Bytes, Reservation)> {
    let announced = body.size_hint().upper().and_then(|size| usize::try_from(size).ok());
    let size = announced.unwrap_or(limit).min(limit);
    let reserved = if size > MESSAGE_LIMIT { size } else { 0 };

    let reservation = dispatcher.budget.reserve(reserved).await?;
    let body = timeout(TRANSFER_TIMEOUT, read_body(body, size)).await;
    let late = |_| RequestError::Malformed("the body didn't arrive in time".to_owned());
    Ok((body.map_err(late)??, reservation))
}

async fn read<T: DeserializeOwned>(body: Body, limit: usize) -> Result<T> {
    decode(&read_body(body, limit).await?)
}

fn decode<T: DeserializeOwned>(body: &Bytes) -> Result<T> {
    Ok(serde_json::from_slice(body).map_err(|error| RequestError::Malformed(error.to_string()))?)
}

#[cfg(test)]
mod tests {
    use tanuki::protocol::HarnessKind;

    use super::*;
    use crate::budget::TransferBudget;
    use crate::settings::{RuntimePool, RuntimeSettings};

    #[tokio::test]
    async fn a_body_over_its_limit_is_refused() {
        let pool = RuntimePool::new("pool-token-with-at-least-32-characters", ["model"]);
        let settings = RuntimeSettings::new(HarnessKind::Rig, pool);
        let dispatcher = Dispatcher::new(settings, TransferBudget::default());

        assert!(receive(&dispatcher, Body::from("hello"), 4).await.is_err());
        assert_eq!(receive(&dispatcher, Body::from("hello"), 5).await.unwrap().0, "hello");
    }
}
