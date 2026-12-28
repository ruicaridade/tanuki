use axum::response::Redirect;
use serde::Deserialize;
use tanuki::garde::Validate;
use tanuki::http::{AdminUser, EditableBot, Json, Path, Query, Router, StatusCode, delete, get, post, put};
use tanuki::prelude::*;

use crate::apps::Apps;
use crate::schema::{
    AppId, SlackAppCreate, SlackAppDetail, SlackWorkspaceCreate, SlackWorkspaceDetail,
    SlackWorkspaceListItem, TeamId,
};
use crate::workspaces::Workspaces;

#[derive(Deserialize, Validate)]
#[garde(allow_unvalidated)]
struct InstallQuery {
    state: String,
    code: Option<String>,
    error: Option<String>,
}

pub fn router() -> Router {
    management().route("/oauth/callback", get(finish_install))
}

pub fn management() -> Router {
    Router::new()
        .route("/workspaces", put(grant_workspace).get(list_workspaces))
        .route("/workspaces/{team_id}", delete(delete_workspace))
        .route("/workspaces/{team_id}/forget", post(forget_workspace))
        .route("/workspaces/{team_id}/apps/{app_id}/forget", post(forget_app))
        .route("/bots/{name}/apps", get(list_apps).post(connect_app))
}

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

async fn list_workspaces(
    _: AdminUser,
    workspaces: Dep<Workspaces>,
) -> Result<Json<Vec<SlackWorkspaceListItem>>> {
    Ok(Json(workspaces.list().await?))
}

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

async fn list_apps(bot: EditableBot, apps: Dep<Apps>) -> Result<Json<Vec<SlackAppDetail>>> {
    Ok(Json(apps.list(&bot).await?))
}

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

async fn finish_install(db: Db, apps: Dep<Apps>, Query(query): Query<InstallQuery>) -> Result<Redirect> {
    let code = query.code.filter(|_| query.error.is_none());
    let landing = apps.install(&query.state, code).await?;
    db.commit().await?;
    Ok(Redirect::to(&landing))
}
