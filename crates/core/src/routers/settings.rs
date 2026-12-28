use tanuki::http::{AdminUser, Json, Path, Router, StatusCode, get, patch, post, put};
use tanuki::prelude::*;
use tanuki::schema::connection::PluginName;
use tanuki::schema::mcp::{McpDeployment, McpToolDeclaration};
use tanuki::schema::settings::{LimitsPatch, McpServerLookup, McpServerUpdate, PluginUpdate, SettingsDetail};

use crate::restart::Restart;
use crate::services::SettingsService;

pub fn router() -> Router {
    Router::new()
        .route("/settings", get(read_settings))
        .route("/settings/limits", patch(update_limits))
        .route("/settings/plugins/{name}", put(update_plugin))
        .route("/settings/mcp-servers", post(create_mcp_server))
        .route("/settings/mcp-servers/{name}", put(update_mcp_server).delete(delete_mcp_server))
        .route("/settings/mcp-servers/tools", post(list_mcp_server_tools))
        .route("/settings/restart", post(restart))
}

async fn read_settings(
    _admin: AdminUser,
    settings: Dep<SettingsService>,
    db: Db,
) -> Result<Json<SettingsDetail>> {
    respond(&settings, &db).await
}

async fn update_limits(
    admin: AdminUser,
    settings: Dep<SettingsService>,
    db: Db,
    Json(draft): Json<LimitsPatch>,
) -> Result<Json<SettingsDetail>> {
    settings.update_limits(draft, admin.id).await?;
    respond(&settings, &db).await
}

async fn update_plugin(
    admin: AdminUser,
    Path(name): Path<PluginName>,
    settings: Dep<SettingsService>,
    db: Db,
    Json(draft): Json<PluginUpdate>,
) -> Result<Json<SettingsDetail>> {
    settings.update_plugin(&name, draft.enabled, admin.id).await?;
    respond(&settings, &db).await
}

async fn create_mcp_server(
    admin: AdminUser,
    settings: Dep<SettingsService>,
    db: Db,
    Json(draft): Json<McpDeployment>,
) -> Result<Json<SettingsDetail>> {
    settings.create_mcp_server(draft, admin.id).await?;
    respond(&settings, &db).await
}

async fn update_mcp_server(
    admin: AdminUser,
    Path(name): Path<PluginName>,
    settings: Dep<SettingsService>,
    db: Db,
    Json(draft): Json<McpServerUpdate>,
) -> Result<Json<SettingsDetail>> {
    settings.update_mcp_server(name, draft, admin.id).await?;
    respond(&settings, &db).await
}

async fn delete_mcp_server(
    admin: AdminUser,
    Path(name): Path<PluginName>,
    settings: Dep<SettingsService>,
    db: Db,
) -> Result<Json<SettingsDetail>> {
    settings.delete_mcp_server(name, admin.id).await?;
    respond(&settings, &db).await
}

async fn list_mcp_server_tools(
    _admin: AdminUser,
    db: Db,
    Json(lookup): Json<McpServerLookup>,
) -> Result<Json<Vec<McpToolDeclaration>>> {
    db.commit().await?;
    Ok(Json(SettingsService::list_upstream_tools(lookup).await?))
}

async fn restart(
    _admin: AdminUser,
    restart: Dep<Restart>,
    settings: Dep<SettingsService>,
    db: Db,
) -> Result<(StatusCode, Json<SettingsDetail>)> {
    restart.request();
    Ok((StatusCode::ACCEPTED, respond(&settings, &db).await?))
}

async fn respond(settings: &SettingsService, db: &Db) -> Result<Json<SettingsDetail>> {
    let detail = settings.detail().await?;
    db.commit().await?;
    Ok(Json(detail))
}
