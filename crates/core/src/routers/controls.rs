use garde::Validate;
use serde::Deserialize;
use tanuki::http::{CurrentUser, Json, OwnedBot, Path, Router, StatusCode, UsableBot, get, put};
use tanuki::prelude::*;
use tanuki::schema::JsonObject;
use tanuki::schema::control::{ApprovalDetail, ApprovalUpdate, ControlUpdate, TaskLimits, WaitingApproval};
use tanuki::schema::parse;
use tanuki::schema::permission::{PermissionDetail, PermissionUpdate, PermissionsPatch};

use crate::models::Approval;
use crate::services::control::ControlService;

#[derive(Deserialize, Validate)]
struct SentControls(#[garde(skip)] JsonObject);

pub fn router() -> Router {
    Router::new()
        .route("/bots/{name}/controls", get(controls).put(change_controls))
        .route("/bots/{name}/controls/tasks", get(task_limits).put(change_task_limits))
        .route("/bots/{name}/permissions", get(permissions).patch(change_permissions))
        .route("/bots/{name}/permissions/{tool}", put(change_permission).delete(clear_permission))
        .route("/bots/{name}/approvals", get(approvals))
        .route("/approvals", get(all_approvals))
        .route("/bots/{name}/approvals/{approval_id}", put(decide_approval))
}

async fn controls(bot: OwnedBot, control: Dep<ControlService>) -> Result<Json<ControlUpdate>> {
    Ok(Json(control.read(&bot).await?))
}

async fn change_controls(
    bot: OwnedBot,
    user: CurrentUser,
    control: Dep<ControlService>,
    db: Db,
    Json(SentControls(sent)): Json<SentControls>,
) -> Result<Json<ControlUpdate>> {
    let grants_sent = sent.contains_key("tool_grants");
    let policy = control.change(&bot, &user, parse(sent.into())?, grants_sent).await?;
    db.commit().await?;
    Ok(Json(policy))
}

async fn task_limits(bot: OwnedBot, control: Dep<ControlService>) -> Result<Json<TaskLimits>> {
    Ok(Json(control.read_task_limits(&bot).await?))
}

async fn change_task_limits(
    bot: OwnedBot,
    user: CurrentUser,
    control: Dep<ControlService>,
    db: Db,
    Json(limits): Json<TaskLimits>,
) -> Result<Json<TaskLimits>> {
    let limits = control.change_task_limits(&bot, &user, limits).await?;
    db.commit().await?;
    Ok(Json(limits))
}

async fn permissions(bot: OwnedBot, control: Dep<ControlService>) -> Result<Json<Vec<PermissionDetail>>> {
    Ok(Json(control.permissions(&bot).await?))
}

async fn change_permissions(
    bot: OwnedBot,
    user: CurrentUser,
    control: Dep<ControlService>,
    db: Db,
    Json(patch): Json<PermissionsPatch>,
) -> Result<StatusCode> {
    control.decide_permissions(&bot, &user, &patch).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn change_permission(
    bot: OwnedBot,
    Path((_name, tool)): Path<(String, String)>,
    user: CurrentUser,
    control: Dep<ControlService>,
    db: Db,
    Json(change): Json<PermissionUpdate>,
) -> Result<StatusCode> {
    control.change_permission(&bot, &user, &tool, change).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn clear_permission(
    bot: OwnedBot,
    Path((_name, tool)): Path<(String, String)>,
    user: CurrentUser,
    control: Dep<ControlService>,
    db: Db,
) -> Result<StatusCode> {
    control.clear_permission(&bot, &user, &tool).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn approvals(
    bot: UsableBot,
    user: CurrentUser,
    control: Dep<ControlService>,
) -> Result<Json<Vec<ApprovalDetail>>> {
    let pending = control.list_approvals(&bot, &user).await?;
    Ok(Json(pending.into_iter().map(Approval::detail).collect()))
}

async fn all_approvals(
    user: CurrentUser,
    control: Dep<ControlService>,
) -> Result<Json<Vec<WaitingApproval>>> {
    Ok(Json(control.list_decidable(&user).await?))
}

async fn decide_approval(
    bot: UsableBot,
    Path((_name, approval_id)): Path<(String, Uuid)>,
    user: CurrentUser,
    control: Dep<ControlService>,
    db: Db,
    Json(decision): Json<ApprovalUpdate>,
) -> Result<Json<ApprovalDetail>> {
    let decided = control.decide_pending(&bot, &user, approval_id, &decision).await?;
    db.commit().await?;
    Ok(Json(decided.detail()))
}
