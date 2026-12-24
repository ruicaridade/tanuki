use garde::Validate;
use serde::Deserialize;
use tanuki::http::{
    CurrentUser, ErrorDetail, InvalidDetail, Json, OpenApiRouter, OwnedBot, Path, StatusCode, UsableBot,
    routes,
};
use tanuki::prelude::*;
use tanuki::schema::JsonObject;
use tanuki::schema::control::{ApprovalDetail, ApprovalUpdate, ControlUpdate, TaskLimits};
use tanuki::schema::parse;
use tanuki::schema::permission::{PermissionDetail, PermissionUpdate};

use crate::models::Approval;
use crate::services::control::ControlService;
use crate::services::expert::{ExpertListItem, ExpertService, ExpertUpdate};

#[derive(Deserialize, Validate)]
struct SentControls(#[garde(skip)] JsonObject);

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(controls, change_controls))
        .routes(routes!(task_limits, change_task_limits))
        .routes(routes!(experts, change_experts))
        .routes(routes!(permissions))
        .routes(routes!(change_permission))
        .routes(routes!(approvals))
        .routes(routes!(decide_approval))
}

#[utoipa::path(
    get,
    path = "/bots/{name}/controls",
    tag = "bots",
    params(("name" = String, Path)),
    responses((status = OK, body = ControlUpdate), (status = UNAUTHORIZED, body = ErrorDetail))
)]
async fn controls(bot: OwnedBot, control: Dep<ControlService>) -> Result<Json<ControlUpdate>> {
    Ok(Json(control.read(&bot).await?))
}

#[utoipa::path(
    put,
    path = "/bots/{name}/controls",
    tag = "bots",
    params(("name" = String, Path)),
    request_body = ControlUpdate,
    responses(
        (status = OK, body = ControlUpdate),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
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

#[utoipa::path(
    get,
    path = "/bots/{name}/controls/tasks",
    tag = "bots",
    params(("name" = String, Path)),
    responses((status = OK, body = TaskLimits), (status = UNAUTHORIZED, body = ErrorDetail))
)]
async fn task_limits(bot: OwnedBot, control: Dep<ControlService>) -> Result<Json<TaskLimits>> {
    Ok(Json(control.read_task_limits(&bot).await?))
}

#[utoipa::path(
    put,
    path = "/bots/{name}/controls/tasks",
    tag = "bots",
    params(("name" = String, Path)),
    request_body = TaskLimits,
    responses(
        (status = OK, body = TaskLimits),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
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

#[utoipa::path(
    get,
    path = "/bots/{name}/experts",
    tag = "bots",
    params(("name" = String, Path)),
    responses((status = OK, body = Vec<ExpertListItem>), (status = UNAUTHORIZED, body = ErrorDetail))
)]
async fn experts(
    bot: OwnedBot,
    user: CurrentUser,
    experts: Dep<ExpertService>,
) -> Result<Json<Vec<ExpertListItem>>> {
    Ok(Json(experts.list_choices(&bot, &user).await?))
}

#[utoipa::path(
    put,
    path = "/bots/{name}/experts",
    tag = "bots",
    params(("name" = String, Path)),
    request_body = ExpertUpdate,
    responses(
        (status = OK, body = Vec<ExpertListItem>),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
async fn change_experts(
    bot: OwnedBot,
    user: CurrentUser,
    experts: Dep<ExpertService>,
    db: Db,
    Json(update): Json<ExpertUpdate>,
) -> Result<Json<Vec<ExpertListItem>>> {
    let chosen = experts.choose(&bot, &user, &update.bots).await?;
    db.commit().await?;
    Ok(Json(chosen))
}

#[utoipa::path(
    get,
    path = "/bots/{name}/permissions",
    tag = "bots",
    params(("name" = String, Path)),
    responses((status = OK, body = Vec<PermissionDetail>), (status = UNAUTHORIZED, body = ErrorDetail))
)]
async fn permissions(bot: OwnedBot, control: Dep<ControlService>) -> Result<Json<Vec<PermissionDetail>>> {
    Ok(Json(control.permissions(&bot).await?))
}

#[utoipa::path(
    put,
    path = "/bots/{name}/permissions/{tool}",
    tag = "bots",
    params(("name" = String, Path), ("tool" = String, Path)),
    request_body = PermissionUpdate,
    responses(
        (status = NO_CONTENT),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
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

#[utoipa::path(
    get,
    path = "/bots/{name}/approvals",
    tag = "bots",
    params(("name" = String, Path)),
    responses((status = OK, body = Vec<ApprovalDetail>), (status = UNAUTHORIZED, body = ErrorDetail))
)]
async fn approvals(
    bot: UsableBot,
    user: CurrentUser,
    control: Dep<ControlService>,
) -> Result<Json<Vec<ApprovalDetail>>> {
    let pending = control.list_approvals(&bot, &user).await?;
    Ok(Json(pending.into_iter().map(Approval::detail).collect()))
}

#[utoipa::path(
    put,
    path = "/bots/{name}/approvals/{approval_id}",
    tag = "bots",
    params(("name" = String, Path), ("approval_id" = Uuid, Path)),
    request_body = ApprovalUpdate,
    responses(
        (status = OK, body = ApprovalDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
async fn decide_approval(
    bot: UsableBot,
    Path((_name, approval_id)): Path<(String, Uuid)>,
    user: CurrentUser,
    control: Dep<ControlService>,
    db: Db,
    Json(decision): Json<ApprovalUpdate>,
) -> Result<Json<ApprovalDetail>> {
    let decided = control.decide_pending(&bot, &user, approval_id, decision.approved).await?;
    db.commit().await?;
    Ok(Json(decided.detail()))
}
