use axum::response::Redirect;
use serde::Deserialize;
use tanuki::garde::Validate;
use tanuki::http::{
    AdminUser, EditableBot, ErrorDetail, Json, OpenApiRouter, Path, Query, StatusCode, routes,
};
use tanuki::prelude::*;
use utoipa::IntoParams;

use crate::apps::Apps;
use crate::schema::{
    AppId, SlackAppCreate, SlackAppDetail, SlackWorkspaceCreate, SlackWorkspaceDetail,
    SlackWorkspaceListItem, TeamId,
};
use crate::workspaces::Workspaces;

#[derive(Deserialize, Validate, IntoParams)]
#[garde(allow_unvalidated)]
#[into_params(parameter_in = Query)]
struct InstallQuery {
    state: String,
    code: Option<String>,
    error: Option<String>,
}

pub fn router() -> OpenApiRouter {
    management().routes(routes!(finish_install))
}

pub fn management() -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(grant_workspace, list_workspaces))
        .routes(routes!(delete_workspace))
        .routes(routes!(forget_workspace))
        .routes(routes!(forget_app))
        .routes(routes!(list_apps, connect_app))
}

#[utoipa::path(
    put,
    path = "/workspaces",
    tag = "slack",
    request_body = SlackWorkspaceCreate,
    responses(
        (status = OK, body = SlackWorkspaceDetail),
        (status = BAD_REQUEST, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = SERVICE_UNAVAILABLE, body = ErrorDetail)
    )
)]
async fn grant_workspace(
    _: AdminUser,
    db: Db,
    workspaces: Dep<Workspaces>,
    Json(grant): Json<SlackWorkspaceCreate>,
) -> Result<Json<SlackWorkspaceDetail>> {
    let workspace = workspaces.grant(&grant).await?;
    db.commit().await?;
    Ok(Json(workspace.detail()))
}

#[utoipa::path(
    get,
    path = "/workspaces",
    tag = "slack",
    responses((status = OK, body = Vec<SlackWorkspaceListItem>), (status = FORBIDDEN, body = ErrorDetail))
)]
async fn list_workspaces(
    _: AdminUser,
    workspaces: Dep<Workspaces>,
) -> Result<Json<Vec<SlackWorkspaceListItem>>> {
    Ok(Json(workspaces.list().await?))
}

#[utoipa::path(
    delete,
    path = "/workspaces/{team_id}",
    tag = "slack",
    params(("team_id" = TeamId, Path)),
    responses(
        (status = NO_CONTENT),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail)
    )
)]
async fn delete_workspace(
    _: AdminUser,
    db: Db,
    workspaces: Dep<Workspaces>,
    Path(team_id): Path<TeamId>,
) -> Result<StatusCode> {
    workspaces.request_removal(&team_id).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/workspaces/{team_id}/forget",
    tag = "slack",
    params(("team_id" = TeamId, Path)),
    responses(
        (status = NO_CONTENT),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail)
    )
)]
async fn forget_workspace(
    admin: AdminUser,
    db: Db,
    apps: Dep<Apps>,
    Path(team_id): Path<TeamId>,
) -> Result<StatusCode> {
    apps.forget_workspace(&team_id, admin.id).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/workspaces/{team_id}/apps/{app_id}/forget",
    tag = "slack",
    params(("team_id" = TeamId, Path), ("app_id" = AppId, Path)),
    responses(
        (status = NO_CONTENT),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail)
    )
)]
async fn forget_app(
    admin: AdminUser,
    db: Db,
    apps: Dep<Apps>,
    Path((team_id, app_id)): Path<(TeamId, AppId)>,
) -> Result<StatusCode> {
    apps.forget_app(&team_id, &app_id, admin.id).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/bots/{name}/apps",
    tag = "slack",
    params(("name" = String, Path)),
    responses(
        (status = OK, body = Vec<SlackAppDetail>),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail)
    )
)]
async fn list_apps(bot: EditableBot, apps: Dep<Apps>) -> Result<Json<Vec<SlackAppDetail>>> {
    Ok(Json(apps.list(&bot).await?))
}

#[utoipa::path(
    post,
    path = "/bots/{name}/apps",
    tag = "slack",
    params(("name" = String, Path)),
    request_body = SlackAppCreate,
    responses(
        (status = ACCEPTED, body = SlackAppDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = SERVICE_UNAVAILABLE, body = ErrorDetail)
    )
)]
async fn connect_app(
    bot: EditableBot,
    db: Db,
    apps: Dep<Apps>,
    Json(connection): Json<SlackAppCreate>,
) -> Result<(StatusCode, Json<SlackAppDetail>)> {
    let app = apps.connect(&bot, &connection.team_id, None).await?;
    db.commit().await?;
    Ok((StatusCode::ACCEPTED, Json(app)))
}

#[utoipa::path(
    get,
    path = "/oauth/callback",
    tag = "slack",
    params(InstallQuery),
    responses((status = SEE_OTHER), (status = BAD_REQUEST, body = ErrorDetail))
)]
async fn finish_install(db: Db, apps: Dep<Apps>, Query(query): Query<InstallQuery>) -> Result<Redirect> {
    let code = query.code.filter(|_| query.error.is_none());
    let landing = apps.install(&query.state, code).await?;
    db.commit().await?;
    Ok(Redirect::to(&landing))
}
