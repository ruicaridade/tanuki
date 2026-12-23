use tanuki::http::{CurrentUser, ErrorDetail, Json, OpenApiRouter, Path, Query, StatusCode, routes};
use tanuki::prelude::*;

use crate::repairs::Repairs;
use crate::reports::Reports;
use crate::schema::{HealthQuery, RecoveryDetail, WorkflowHealthListItem};

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(approve_repair))
        .routes(routes!(workflow_recovery))
        .routes(routes!(workflow_health))
}

#[utoipa::path(
    post,
    path = "/{workflow_id}/recovery/{approval_id}/approve",
    tag = "maintenance",
    params(("workflow_id" = Uuid, Path), ("approval_id" = Uuid, Path)),
    responses(
        (status = NO_CONTENT),
        (status = BAD_REQUEST, body = ErrorDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail)
    )
)]
async fn approve_repair(
    user: CurrentUser,
    Path((workflow_id, approval_id)): Path<(Uuid, Uuid)>,
    repairs: Dep<Repairs>,
    db: Db,
) -> Result<StatusCode> {
    repairs.approve(&user, workflow_id, approval_id).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/{workflow_id}/recovery",
    tag = "maintenance",
    params(("workflow_id" = Uuid, Path)),
    responses((status = OK, body = Option<RecoveryDetail>), (status = UNAUTHORIZED, body = ErrorDetail))
)]
async fn workflow_recovery(
    user: CurrentUser,
    Path(workflow_id): Path<Uuid>,
    reports: Dep<Reports>,
) -> Result<Json<Option<RecoveryDetail>>> {
    Ok(Json(reports.recovery(&user, workflow_id).await?))
}

#[utoipa::path(
    get,
    path = "/health",
    tag = "maintenance",
    params(HealthQuery),
    responses((status = OK, body = [WorkflowHealthListItem]), (status = UNAUTHORIZED, body = ErrorDetail))
)]
async fn workflow_health(
    user: CurrentUser,
    Query(query): Query<HealthQuery>,
    reports: Dep<Reports>,
) -> Result<Json<Vec<WorkflowHealthListItem>>> {
    Ok(Json(reports.health(&user, query.days).await?))
}
