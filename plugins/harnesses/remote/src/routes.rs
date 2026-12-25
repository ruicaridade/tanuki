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
    AdminUser, CurrentUser, Json, OpenApiRouter, OwnedBot, Path, RequestError, StatusCode, UsableBot,
    read_body, read_body_within, routes,
};
use tanuki::plugin::ModelOffer;
use tanuki::prelude::*;
use tanuki::protocol::{
    AccountKind, AccountProgress, AccountReply, AccountWorker, ComputerReadiness, JOB_HEADER, OFFERED_MODELS,
    Receipt, Registration, RuntimeEvent, VERSION,
};
use tanuki::schema::mcp::McpRequest;
use tanuki::services::{Computer, ComputerRequest, Models};
use tanuki::transfers::{TransferBudget, reserved};

use crate::accounts::Accounts;
use crate::credential::Credential;
use crate::dispatcher::{Dispatcher, EVENT_LIMIT};
use crate::errors::WorkerError;
use crate::lease::Access;
use crate::schema::{AccountDetail, SignInAnswer, SignInCreate, WorkerDetail, WorkerUpdate};

const MESSAGE_LIMIT: usize = 1024 * 1024;
const ACCOUNT_LIMIT: usize = 64 * 1024;
const TRANSFER_TIMEOUT: Duration = Duration::from_secs(120);
const COMPUTER_PATHS: [&str; 3] = ["jobs", "skills", "tools"];

type Workers = State<Arc<Dispatcher>>;

pub fn router(dispatcher: Arc<Dispatcher>) -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(list_workers))
        .routes(routes!(update_worker))
        .routes(routes!(read_account, start_sign_in, answer_sign_in, sign_out))
        .route("/claim", post(claim))
        .route("/accounts/claim", post(claim_account))
        .route("/accounts/tasks/{id}", post(follow_account))
        .route("/{execution}/events", post(report_event))
        .route("/{execution}/mcp", post(call_tool))
        .route("/{execution}/computer", post(wake_computer))
        .route("/{execution}/computer/{*path}", any(use_computer))
        .with_state(dispatcher)
}

async fn claim(
    State(dispatcher): Workers,
    credential: Credential,
    models: Dep<dyn Models>,
    db: Db,
    body: Body,
) -> Result<Response> {
    let registration: Registration = read(body, MESSAGE_LIMIT).await?;

    if registration.version != VERSION || registration.models.is_empty() {
        let reason = format!("a worker needs protocol version {VERSION} and at least one model");
        return Err(RequestError::Malformed(reason).into());
    }

    let count = registration.models.len();
    if count > OFFERED_MODELS || !registration.models.iter().all(ModelChoice::is_valid) {
        let reason = format!("a worker offers up to {OFFERED_MODELS} models, each with an ID and a name");
        return Err(RequestError::Malformed(reason).into());
    }

    if !registration.account.as_ref().is_none_or(AccountKind::is_valid) {
        let reason = "a worker's account needs a name and up to 10 ways to sign in".to_owned();
        return Err(RequestError::Malformed(reason).into());
    }

    let pool = dispatcher.admit(&credential, &registration)?;
    if !dispatcher.knows(registration.worker) {
        let offer = ModelOffer {
            runtime: registration.runtime.clone(),
            pool: pool.id(),
            models: registration.models.clone(),
        };
        models.offer(offer).await?;
        db.commit().await?;
    }

    let assignment = dispatcher.claim(&credential, registration).await?;
    Ok(answer(assignment, StatusCode::NO_CONTENT))
}

async fn claim_account(
    State(dispatcher): Workers,
    credential: Credential,
    accounts: Dep<Accounts>,
    db: Db,
    body: Body,
) -> Result<Response> {
    dispatcher.find_pool(&credential)?;
    let worker: AccountWorker = read(body, ACCOUNT_LIMIT).await?;

    if worker.version != VERSION {
        let reason = format!("a worker needs protocol version {VERSION}");
        return Err(RequestError::Malformed(reason).into());
    }

    dispatcher.check_trusted(worker.worker)?;
    let task = accounts.claim(&dispatcher.settings.name).await?;
    db.commit().await?;
    Ok(answer(task, StatusCode::NO_CONTENT))
}

async fn follow_account(
    State(dispatcher): Workers,
    credential: Credential,
    accounts: Dep<Accounts>,
    db: Db,
    Path(id): Path<Uuid>,
    body: Body,
) -> Result<Json<AccountReply>> {
    dispatcher.find_pool(&credential)?;
    let progress: AccountProgress = read(body, ACCOUNT_LIMIT).await?;

    if matches!(&progress, AccountProgress::Working { step: Some(step) } if !step.is_valid()) {
        return Err(RequestError::Malformed("a sign-in needs a short HTTPS link".to_owned()).into());
    }

    let reply = accounts.follow(&dispatcher.settings.name, id, &progress).await?;
    db.commit().await?;
    Ok(Json(reply))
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
        runtime: Some(dispatcher.settings.name.clone()),
        user_id: admin.id,
        state: update.state.to_string(),
    };
    events.emit(updated).await?;
    db.commit().await?;

    dispatcher.update_worker(identifier, update.state);
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/bots/{name}/account",
    params(("name" = String, Path)),
    responses((status = OK, body = AccountDetail))
)]
async fn read_account(
    State(dispatcher): Workers,
    bot: UsableBot,
    CurrentUser(user): CurrentUser,
    accounts: Dep<Accounts>,
) -> Result<Json<AccountDetail>> {
    Ok(Json(accounts.detail(&dispatcher.settings.name, &bot, &user, dispatcher.account()).await?))
}

#[utoipa::path(
    post,
    path = "/bots/{name}/account",
    params(("name" = String, Path)),
    request_body = SignInCreate,
    responses((status = NO_CONTENT))
)]
async fn start_sign_in(
    State(dispatcher): Workers,
    bot: OwnedBot,
    accounts: Dep<Accounts>,
    db: Db,
    Json(wanted): Json<SignInCreate>,
) -> Result<StatusCode> {
    accounts.sign_in(&dispatcher.settings.name, bot.id, dispatcher.account(), &wanted.method).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    put,
    path = "/bots/{name}/account",
    params(("name" = String, Path)),
    request_body = SignInAnswer,
    responses((status = NO_CONTENT))
)]
async fn answer_sign_in(
    State(dispatcher): Workers,
    bot: OwnedBot,
    accounts: Dep<Accounts>,
    db: Db,
    Json(answer): Json<SignInAnswer>,
) -> Result<StatusCode> {
    accounts.answer(&dispatcher.settings.name, bot.id, answer.code.as_str()).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete,
    path = "/bots/{name}/account",
    params(("name" = String, Path)),
    responses((status = NO_CONTENT))
)]
async fn sign_out(
    State(dispatcher): Workers,
    bot: OwnedBot,
    accounts: Dep<Accounts>,
    db: Db,
) -> Result<StatusCode> {
    accounts.sign_out(&dispatcher.settings.name, bot.id).await?;
    db.commit().await?;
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
