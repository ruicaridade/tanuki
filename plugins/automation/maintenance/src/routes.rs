use tanuki::http::{CurrentUser, Json, Path, Query, Router, StatusCode, get, post};
use tanuki::prelude::*;

use crate::repairs::Repairs;
use crate::reports::Reports;
use crate::schema::{HealthQuery, RecoveryDetail, WorkflowHealthListItem};

pub fn router() -> Router {
    Router::new()
        .route("/{workflow_id}/recovery/{approval_id}/approve", post(approve_repair))
        .route("/{workflow_id}/recovery", get(workflow_recovery))
        .route("/health", get(workflow_health))
}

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

async fn workflow_recovery(
    user: CurrentUser,
    Path(workflow_id): Path<Uuid>,
    reports: Dep<Reports>,
) -> Result<Json<Option<RecoveryDetail>>> {
    Ok(Json(reports.recovery(&user, workflow_id).await?))
}

async fn workflow_health(
    user: CurrentUser,
    Query(query): Query<HealthQuery>,
    reports: Dep<Reports>,
) -> Result<Json<Vec<WorkflowHealthListItem>>> {
    Ok(Json(reports.health(&user, query.days).await?))
}
