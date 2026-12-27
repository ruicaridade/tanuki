use tanuki::http::{AdminUser, ErrorDetail, InvalidDetail, Json, OpenApiRouter, Path, StatusCode, routes};
use tanuki::prelude::*;
use tanuki::schema::connection::PluginName;
use tanuki::schema::mcp::{McpDeployment, McpToolDeclaration};
use tanuki::schema::settings::{LimitsPatch, McpServerLookup, McpServerUpdate, PluginUpdate, SettingsDetail};

use crate::restart::Restart;
use crate::services::SettingsService;

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(read_settings))
        .routes(routes!(update_limits))
        .routes(routes!(update_plugin))
        .routes(routes!(create_mcp_server))
        .routes(routes!(update_mcp_server, delete_mcp_server))
        .routes(routes!(list_mcp_server_tools))
        .routes(routes!(restart))
}

#[utoipa::path(
    get,
    path = "/settings",
    tag = "settings",
    responses(
        (status = OK, body = SettingsDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
    )
)]
async fn read_settings(
    _admin: AdminUser,
    settings: Dep<SettingsService>,
    db: Db,
) -> Result<Json<SettingsDetail>> {
    respond(&settings, &db).await
}

#[utoipa::path(
    patch,
    path = "/settings/limits",
    tag = "settings",
    request_body = LimitsPatch,
    responses(
        (status = OK, body = SettingsDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
async fn update_limits(
    admin: AdminUser,
    settings: Dep<SettingsService>,
    db: Db,
    Json(draft): Json<LimitsPatch>,
) -> Result<Json<SettingsDetail>> {
    settings.update_limits(draft, admin.id).await?;
    respond(&settings, &db).await
}

#[utoipa::path(
    put,
    path = "/settings/plugins/{name}",
    tag = "settings",
    params(("name" = PluginName, Path)),
    request_body = PluginUpdate,
    responses(
        (status = OK, body = SettingsDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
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

#[utoipa::path(
    post,
    path = "/settings/mcp-servers",
    tag = "settings",
    request_body = McpDeployment,
    responses(
        (status = OK, body = SettingsDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
async fn create_mcp_server(
    admin: AdminUser,
    settings: Dep<SettingsService>,
    db: Db,
    Json(draft): Json<McpDeployment>,
) -> Result<Json<SettingsDetail>> {
    settings.create_mcp_server(draft, admin.id).await?;
    respond(&settings, &db).await
}

#[utoipa::path(
    put,
    path = "/settings/mcp-servers/{name}",
    tag = "settings",
    params(("name" = PluginName, Path)),
    request_body = McpServerUpdate,
    responses(
        (status = OK, body = SettingsDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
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

#[utoipa::path(
    delete,
    path = "/settings/mcp-servers/{name}",
    tag = "settings",
    params(("name" = PluginName, Path)),
    responses(
        (status = OK, body = SettingsDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail),
    )
)]
async fn delete_mcp_server(
    admin: AdminUser,
    Path(name): Path<PluginName>,
    settings: Dep<SettingsService>,
    db: Db,
) -> Result<Json<SettingsDetail>> {
    settings.delete_mcp_server(name, admin.id).await?;
    respond(&settings, &db).await
}

#[utoipa::path(
    post,
    path = "/settings/mcp-servers/tools",
    tag = "settings",
    request_body = McpServerLookup,
    responses(
        (status = OK, body = Vec<McpToolDeclaration>),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
async fn list_mcp_server_tools(
    _admin: AdminUser,
    db: Db,
    Json(lookup): Json<McpServerLookup>,
) -> Result<Json<Vec<McpToolDeclaration>>> {
    db.commit().await?;
    Ok(Json(SettingsService::list_upstream_tools(lookup).await?))
}

#[utoipa::path(
    post,
    path = "/settings/restart",
    tag = "settings",
    responses(
        (status = ACCEPTED, body = SettingsDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
    )
)]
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
