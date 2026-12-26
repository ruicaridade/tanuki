use std::sync::Arc;
use std::time::Duration;

use axum::extract::rejection::{JsonRejection, PathRejection, QueryRejection};
use axum::extract::ws::WebSocketUpgrade;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::{DefaultBodyLimit, Path, Query, Request, State};
use axum::http::StatusCode;
use axum::http::header::AUTHORIZATION;
use axum::middleware::{Next, from_fn_with_state};
use axum::response::Response;
use axum::routing::{delete, get, put};
use axum::{Json, Router};
use subtle::ConstantTimeEq;
use tanuki_protocol::{
    ADAPTER_VERSION, AdapterOffer, LARGEST_ADAPTER_MESSAGE, LARGEST_PASSED_MESSAGE, MachineName,
    MachineStart, MachineState, OfferRead,
};
use tokio::time::timeout;
use tower::limit::GlobalConcurrencyLimitLayer;
use tower_http::timeout::TimeoutLayer;

use crate::error::{AdapterError, Result};
use crate::passage::{Passages, pass};
use crate::{Adapter, Connection};

const SCHEME: &str = "Bearer ";
const MOST_REQUESTS: usize = 64;
const REQUEST_LIMIT: Duration = Duration::from_secs(110);
const CONNECT_LIMIT: Duration = Duration::from_secs(5);

struct Served {
    adapter: Arc<dyn Adapter>,
    token: String,
    passages: Passages,
}

type Here = State<Arc<Served>>;
type Name = Result<Path<MachineName>, PathRejection>;

pub fn router(adapter: Arc<dyn Adapter>, token: &str) -> Router {
    let served = Arc::new(Served { adapter, token: token.to_owned(), passages: Passages::default() });

    let bounded = Router::new()
        .route("/offer", get(offer))
        .route("/machines/{name}", put(start).get(state).delete(stop))
        .route("/machines/{name}/disk", delete(erase))
        .layer(TimeoutLayer::with_status_code(StatusCode::GATEWAY_TIMEOUT, REQUEST_LIMIT))
        .layer(GlobalConcurrencyLimitLayer::new(MOST_REQUESTS));
    let known = bounded
        .route("/machines/{name}/connection", get(connect))
        .layer(DefaultBodyLimit::max(LARGEST_ADAPTER_MESSAGE));

    Router::new()
        .nest(&format!("/{ADAPTER_VERSION}"), known)
        .fallback(async || AdapterError::WrongVersion)
        .layer(from_fn_with_state(served.clone(), check_token))
        .route("/livez", get(async || StatusCode::NO_CONTENT))
        .with_state(served)
}

async fn check_token(State(served): Here, request: Request, next: Next) -> Result<Response> {
    let given = request.headers().get(AUTHORIZATION).and_then(|value| value.to_str().ok());
    let token = given.and_then(|value| value.strip_prefix(SCHEME)).unwrap_or_default();

    if !bool::from(token.as_bytes().ct_eq(served.token.as_bytes())) {
        return Err(AdapterError::Unauthorized);
    }

    Ok(next.run(request).await)
}

async fn offer(
    State(served): Here,
    wanted: Result<Query<OfferRead>, QueryRejection>,
) -> Result<Json<AdapterOffer>> {
    let Query(wanted) = wanted.map_err(|error| AdapterError::Invalid(error.body_text()))?;
    let isolation = served.adapter.isolation().await?;

    Ok(Json(AdapterOffer { isolation, revision: served.adapter.revision(wanted.browser) }))
}

async fn start(
    State(served): Here,
    name: Name,
    machine: Result<Json<MachineStart>, JsonRejection>,
) -> Result<StatusCode> {
    let name = named(name)?;
    let Json(machine) = machine.map_err(|error| AdapterError::Invalid(error.body_text()))?;

    served.adapter.start(&name, machine).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn state(State(served): Here, name: Name) -> Result<Json<MachineState>> {
    Ok(Json(served.adapter.state(&named(name)?).await?))
}

async fn stop(State(served): Here, name: Name) -> Result<StatusCode> {
    served.adapter.stop(&named(name)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn erase(State(served): Here, name: Name) -> Result<StatusCode> {
    served.adapter.erase(&named(name)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn connect(
    State(served): Here,
    name: Name,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Result<Response> {
    let name = named(name)?;
    let upgrade = upgrade.map_err(|error| AdapterError::Invalid(error.body_text()))?;
    let place = served.passages.enter(&name)?;

    let connecting = timeout(CONNECT_LIMIT, served.adapter.connect(&name)).await;
    let computer: Box<dyn Connection> = connecting.map_err(|_| AdapterError::NotRunning)??;

    Ok(upgrade
        .max_message_size(LARGEST_PASSED_MESSAGE)
        .max_frame_size(LARGEST_PASSED_MESSAGE)
        .write_buffer_size(0)
        .on_upgrade(async move |core| {
            pass(core, computer).await;
            drop(place);
        }))
}

fn named(name: Name) -> Result<MachineName> {
    name.map(|Path(name)| name).map_err(|error| AdapterError::Invalid(error.body_text()))
}
