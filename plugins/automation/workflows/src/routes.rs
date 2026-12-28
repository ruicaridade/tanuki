use tanuki::http::{CurrentUser, EditableBot, Json, Path, Router, StatusCode, delete, get, post};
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

pub fn router() -> Router {
    Router::new()
        .route("/simulate", post(simulate_workflow))
        .route("/capabilities", get(list_capabilities))
        .route("/", get(list_workflows))
        .route("/bots/{name}", post(save_workflow))
        .route("/bots/{name}/drafts/{draft_id}", delete(discard_draft))
        .route("/{workflow_id}/revisions", get(list_revisions))
        .route("/notifications", get(list_notifications))
}

pub fn dashboard_router() -> Router {
    Router::new()
        .route("/workflows/simulate", post(simulate_workflow))
        .route("/workflows/capabilities", get(list_capabilities))
        .route("/workflows", get(list_workflows))
        .route("/bots/{name}/workflows", post(save_workflow))
        .route("/bots/{name}/drafts/{draft_id}", delete(discard_draft))
        .route("/notifications", get(list_notifications))
}

async fn simulate_workflow(
    _user: CurrentUser,
    Json(request): Json<SimulationCreate>,
) -> Json<SimulationDetail> {
    Json(simulate(&request))
}

async fn list_capabilities(user: CurrentUser, capabilities: Dep<Capabilities>) -> Json<WorkflowCapabilities> {
    Json(capabilities.offered(&user))
}

async fn list_workflows(
    user: CurrentUser,
    library: Dep<WorkflowLibrary>,
) -> Result<Json<Vec<WorkflowDetail>>> {
    Ok(Json(library.workflows(&user).await?))
}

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

async fn list_revisions(
    user: CurrentUser,
    Path(workflow_id): Path<Uuid>,
    library: Dep<WorkflowLibrary>,
) -> Result<Json<Vec<RevisionDetail>>> {
    Ok(Json(library.revisions(&user, workflow_id).await?))
}

async fn list_notifications(
    user: CurrentUser,
    library: Dep<WorkflowLibrary>,
) -> Result<Json<Vec<NotificationListItem>>> {
    Ok(Json(library.notifications(&user).await?))
}
