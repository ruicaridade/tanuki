use tanuki::http::{
    AdminUser, EditableBot, ErrorDetail, InvalidDetail, Json, OpenApiRouter, Path, StatusCode, routes,
};
use tanuki::prelude::*;
use tanuki::schema::connection::{
    BotConnectionDetail, BotConnectionUpdate, ConnectionCreate, ConnectionDetail, ConnectionListItem,
    ConnectionName, ConnectionPatch, ConnectionTypeListItem, PluginName,
};
use tanuki::services::{Bots, Connections};

pub fn router() -> OpenApiRouter {
    OpenApiRouter::new()
        .routes(routes!(list_connection_types))
        .routes(routes!(list_connections, create_connection))
        .routes(routes!(read_connection, update_connection, delete_connection))
        .routes(routes!(check_connection))
        .routes(routes!(list_bot_connections))
        .routes(routes!(put_bot_connection, delete_bot_connection))
}

#[utoipa::path(
    get,
    path = "/connections/types",
    tag = "connections",
    responses(
        (status = OK, body = Vec<ConnectionTypeListItem>),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
    )
)]
async fn list_connection_types(
    _admin: AdminUser,
    connections: Dep<dyn Connections>,
) -> Json<Vec<ConnectionTypeListItem>> {
    Json(connections.list_types())
}

#[utoipa::path(
    get,
    path = "/connections",
    tag = "connections",
    responses(
        (status = OK, body = Vec<ConnectionListItem>),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
    )
)]
async fn list_connections(
    _admin: AdminUser,
    connections: Dep<dyn Connections>,
    db: Db,
) -> Result<Json<Vec<ConnectionListItem>>> {
    let found = connections.list().await?;
    db.commit().await?;
    Ok(Json(found))
}

#[utoipa::path(
    post,
    path = "/connections",
    tag = "connections",
    request_body = ConnectionCreate,
    responses(
        (status = CREATED, body = ConnectionDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
async fn create_connection(
    admin: AdminUser,
    connections: Dep<dyn Connections>,
    db: Db,
    Json(draft): Json<ConnectionCreate>,
) -> Result<(StatusCode, Json<ConnectionDetail>)> {
    let created = connections.create(draft, Some(admin.id)).await?;
    db.commit().await?;
    Ok((StatusCode::CREATED, Json(created)))
}

#[utoipa::path(
    get,
    path = "/connections/{plugin}/{name}",
    tag = "connections",
    params(("plugin" = PluginName, Path), ("name" = ConnectionName, Path)),
    responses(
        (status = OK, body = ConnectionDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
    )
)]
async fn read_connection(
    _admin: AdminUser,
    Path((plugin, name)): Path<(PluginName, ConnectionName)>,
    connections: Dep<dyn Connections>,
    db: Db,
) -> Result<Json<ConnectionDetail>> {
    let found = connections.read(&plugin, &name).await?;
    db.commit().await?;
    Ok(Json(found))
}

#[utoipa::path(
    patch,
    path = "/connections/{plugin}/{name}",
    tag = "connections",
    params(("plugin" = PluginName, Path), ("name" = ConnectionName, Path)),
    request_body = ConnectionPatch,
    responses(
        (status = OK, body = ConnectionDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
async fn update_connection(
    admin: AdminUser,
    Path((plugin, name)): Path<(PluginName, ConnectionName)>,
    connections: Dep<dyn Connections>,
    db: Db,
    Json(changes): Json<ConnectionPatch>,
) -> Result<Json<ConnectionDetail>> {
    let updated = connections.update(&plugin, &name, changes, Some(admin.id)).await?;
    db.commit().await?;
    Ok(Json(updated))
}

#[utoipa::path(
    delete,
    path = "/connections/{plugin}/{name}",
    tag = "connections",
    params(("plugin" = PluginName, Path), ("name" = ConnectionName, Path)),
    responses(
        (status = NO_CONTENT),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = CONFLICT, body = ErrorDetail),
    )
)]
async fn delete_connection(
    admin: AdminUser,
    Path((plugin, name)): Path<(PluginName, ConnectionName)>,
    connections: Dep<dyn Connections>,
    db: Db,
) -> Result<StatusCode> {
    connections.delete(&plugin, &name, Some(admin.id)).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/connections/{plugin}/{name}/check",
    tag = "connections",
    params(("plugin" = PluginName, Path), ("name" = ConnectionName, Path)),
    responses(
        (status = NO_CONTENT),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = ErrorDetail),
    )
)]
async fn check_connection(
    _admin: AdminUser,
    Path((plugin, name)): Path<(PluginName, ConnectionName)>,
    connections: Dep<dyn Connections>,
) -> Result<StatusCode> {
    connections.check(&plugin, &name).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    get,
    path = "/bots/{name}/connections",
    tag = "bots",
    params(("name" = String, Path)),
    responses(
        (status = OK, body = Vec<BotConnectionDetail>),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
    )
)]
async fn list_bot_connections(
    bot: EditableBot,
    connections: Dep<dyn Connections>,
    db: Db,
) -> Result<Json<Vec<BotConnectionDetail>>> {
    let found = connections.list_for_bot(&bot).await?;
    db.commit().await?;
    Ok(Json(found))
}

#[utoipa::path(
    put,
    path = "/bots/{name}/connections/{plugin}",
    tag = "bots",
    params(("name" = String, Path), ("plugin" = PluginName, Path)),
    request_body = BotConnectionUpdate,
    responses(
        (status = OK, body = BotConnectionDetail),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
        (status = UNPROCESSABLE_ENTITY, body = InvalidDetail),
    )
)]
async fn put_bot_connection(
    admin: AdminUser,
    Path((name, plugin)): Path<(String, PluginName)>,
    bots: Dep<dyn Bots>,
    connections: Dep<dyn Connections>,
    db: Db,
    Json(request): Json<BotConnectionUpdate>,
) -> Result<Json<BotConnectionDetail>> {
    let bot = bots.get(&name).await?;
    let assigned = connections.assign(&bot, &plugin, request, Some(admin.id)).await?;
    db.commit().await?;
    Ok(Json(assigned))
}

#[utoipa::path(
    delete,
    path = "/bots/{name}/connections/{plugin}",
    tag = "bots",
    params(("name" = String, Path), ("plugin" = PluginName, Path)),
    responses(
        (status = NO_CONTENT),
        (status = UNAUTHORIZED, body = ErrorDetail),
        (status = FORBIDDEN, body = ErrorDetail),
        (status = NOT_FOUND, body = ErrorDetail),
    )
)]
async fn delete_bot_connection(
    admin: AdminUser,
    Path((name, plugin)): Path<(String, PluginName)>,
    bots: Dep<dyn Bots>,
    connections: Dep<dyn Connections>,
    db: Db,
) -> Result<StatusCode> {
    let bot = bots.get(&name).await?;
    connections.unassign(&bot, &plugin, Some(admin.id)).await?;
    db.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
