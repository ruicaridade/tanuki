use garde::Validate;
use serde::Deserialize;
use tanuki::Result;
use tanuki::axum::extract::Request;
use tanuki::axum::response::Response;
use tanuki::context::Context;
use tanuki::db::Db;
use tanuki::event::Payload;
use tanuki::http::{AdminUser, ErrorDetail, Json, OpenApiRouter, Path, Query, StatusCode, routes};
use tanuki::plugin::PluginError;
use tanuki::scope::{Dep, Scope};
use tanuki::tracing::field::Empty;
use tanuki::tracing::{Instrument, info_span};
use utoipa::IntoParams;
use uuid::Uuid;

use crate::services::FailedHookService;

#[derive(Deserialize, IntoParams, Validate)]
#[into_params(parameter_in = Query)]
struct FailureFilter {
    #[garde(skip)]
    before: Option<Uuid>,
    #[serde(default = "page")]
    #[garde(range(min = 1, max = 100))]
    #[param(default = 50, minimum = 1, maximum = 100)]
    limit: i64,
}

fn page() -> i64 {
    50
}

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(receive_events))
        .routes(routes!(list_failures))
        .routes(routes!(retry_failure))
        .routes(routes!(resolve_failure))
}

#[utoipa::path(
    post,
    path = "/events/{plugin}",
    tag = "events",
    params(("plugin" = String, Path)),
    responses((status = OK), (status = NOT_FOUND, body = ErrorDetail))
)]
async fn receive_events(
    Path(name): Path<String>,
    context: Dep<Context>,
    scope: Scope,
    request: Request,
) -> Result<Response> {
    let source = context.registry.find(&name).and_then(|plugin| plugin.event_source());
    let source = source.ok_or_else(|| PluginError::NotFound { name: name.clone() })?;
    let span = info_span!(
        "receive",
        otel.name = format!("{name}.receive"),
        otel.kind = "server",
        tanuki.events = Empty
    );

    let receive = async {
        let ingress = source.receive(&scope, request).await?;
        span.record("tanuki.events", ingress.events.len());

        for event in ingress.events {
            scope.events().emit(event).await?;
        }

        Ok::<_, tanuki::Error>(ingress.response)
    };
    let response = receive.instrument(span.clone()).await?;

    scope.db().commit().await?;
    Ok(response)
}

#[utoipa::path(
    get,
    path = "/hook-failures",
    tag = "events",
    params(FailureFilter),
    responses((status = OK, body = Vec<Object>))
)]
async fn list_failures(
    _admin: AdminUser,
    failed: Dep<FailedHookService>,
    Query(filter): Query<FailureFilter>,
) -> Result<Json<Vec<Payload>>> {
    let found = failed.list(filter.before, filter.limit).await?;
    Ok(Json(found.iter().map(|failure| failure.payload()).collect::<Result<_, _>>()?))
}

#[utoipa::path(
    post,
    path = "/hook-failures/{failure_id}/retry",
    tag = "events",
    params(("failure_id" = Uuid, Path)),
    responses(
        (status = ACCEPTED, body = Object),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail),
    )
)]
async fn retry_failure(
    Path(failure_id): Path<Uuid>,
    admin: AdminUser,
    failed: Dep<FailedHookService>,
    db: Db,
) -> Result<(StatusCode, Json<Payload>)> {
    let requested = failed.retry(failure_id, admin.id).await?;
    db.commit().await?;
    Ok((StatusCode::ACCEPTED, Json(requested.payload()?)))
}

#[utoipa::path(
    post,
    path = "/hook-failures/{failure_id}/resolve",
    tag = "events",
    params(("failure_id" = Uuid, Path)),
    responses((status = OK, body = Object), (status = NOT_FOUND, body = ErrorDetail))
)]
async fn resolve_failure(
    Path(failure_id): Path<Uuid>,
    admin: AdminUser,
    failed: Dep<FailedHookService>,
    db: Db,
) -> Result<Json<Payload>> {
    let resolved = failed.resolve(failure_id, admin.id).await?;
    db.commit().await?;
    Ok(Json(resolved.payload()?))
}
