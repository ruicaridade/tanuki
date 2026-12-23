use axum::routing::{delete, get, post};
use tanuki::http::{CurrentUser, EditableBot, ErrorDetail, Json, OpenApiRouter, Path, StatusCode, routes};
use tanuki::prelude::*;

use crate::capabilities::Capabilities;
use crate::library::WorkflowLibrary;
use crate::publisher::WorkflowPublisher;
use crate::schema::{
    NotificationListItem, RevisionDetail, SimulationCreate, SimulationDetail, WorkflowCapabilities,
    WorkflowDetail, WorkflowSave,
};
use crate::service::WorkflowService;
use crate::simulation::simulate;

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(simulate_workflow))
        .routes(routes!(list_capabilities))
        .routes(routes!(list_workflows))
        .routes(routes!(save_workflow))
        .routes(routes!(discard_draft))
        .routes(routes!(list_revisions))
        .routes(routes!(list_notifications))
}

pub fn dashboard_router() -> OpenApiRouter {
    OpenApiRouter::new()
        .route("/workflows/simulate", post(simulate_workflow))
        .route("/workflows/capabilities", get(list_capabilities))
        .route("/workflows", get(list_workflows))
        .route("/bots/{name}/workflows", post(save_workflow))
        .route("/bots/{name}/drafts/{draft_id}", delete(discard_draft))
        .route("/notifications", get(list_notifications))
}

#[utoipa::path(
    post,
    path = "/simulate",
    tag = "workflows",
    responses((status = OK, body = SimulationDetail), (status = UNAUTHORIZED, body = ErrorDetail))
)]
async fn simulate_workflow(
    _user: CurrentUser,
    Json(request): Json<SimulationCreate>,
) -> Json<SimulationDetail> {
    Json(simulate(&request))
}

#[utoipa::path(
    get,
    path = "/capabilities",
    tag = "workflows",
    responses((status = OK, body = WorkflowCapabilities), (status = UNAUTHORIZED, body = ErrorDetail))
)]
async fn list_capabilities(user: CurrentUser, capabilities: Dep<Capabilities>) -> Json<WorkflowCapabilities> {
    Json(capabilities.offered(&user))
}

#[utoipa::path(
    get,
    path = "",
    tag = "workflows",
    responses((status = OK, body = [WorkflowDetail]), (status = UNAUTHORIZED, body = ErrorDetail))
)]
async fn list_workflows(
    user: CurrentUser,
    library: Dep<WorkflowLibrary>,
) -> Result<Json<Vec<WorkflowDetail>>> {
    Ok(Json(library.workflows(&user).await?))
}

#[utoipa::path(
    post,
    path = "/bots/{name}",
    tag = "workflows",
    params(("name" = String, Path)),
    responses(
        (status = CREATED, body = WorkflowDetail),
        (status = BAD_REQUEST, body = ErrorDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail)
    )
)]
async fn save_workflow(
    user: CurrentUser,
    bot: EditableBot,
    workflows: Dep<WorkflowService>,
    db: Db,
    Json(draft): Json<WorkflowSave>,
) -> Result<(StatusCode, Json<WorkflowDetail>)> {
    let saved = workflows.save(&bot, &user, draft).await?;
    db.commit().await?;
    Ok((StatusCode::CREATED, Json(saved)))
}

#[utoipa::path(
    delete,
    path = "/bots/{name}/drafts/{draft_id}",
    tag = "workflows",
    params(("name" = String, Path), ("draft_id" = Uuid, Path)),
    responses(
        (status = NO_CONTENT),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail)
    )
)]
async fn discard_draft(
    user: CurrentUser,
    bot: EditableBot,
    Path(target): Path<(String, Uuid)>,
    publisher: Dep<WorkflowPublisher>,
    db: Db,
) -> Result<StatusCode> {
    let (_, draft_id) = target;
    publisher.discard(&bot, &user, draft_id).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/{workflow_id}/revisions",
    tag = "workflows",
    params(("workflow_id" = Uuid, Path)),
    responses((status = OK, body = [RevisionDetail]), (status = UNAUTHORIZED, body = ErrorDetail))
)]
async fn list_revisions(
    user: CurrentUser,
    Path(workflow_id): Path<Uuid>,
    library: Dep<WorkflowLibrary>,
) -> Result<Json<Vec<RevisionDetail>>> {
    Ok(Json(library.revisions(&user, workflow_id).await?))
}

#[utoipa::path(
    get,
    path = "/notifications",
    tag = "workflows",
    responses((status = OK, body = [NotificationListItem]), (status = UNAUTHORIZED, body = ErrorDetail))
)]
async fn list_notifications(
    user: CurrentUser,
    library: Dep<WorkflowLibrary>,
) -> Result<Json<Vec<NotificationListItem>>> {
    Ok(Json(library.notifications(&user).await?))
}
