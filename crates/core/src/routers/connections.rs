use tanuki::http::{AdminUser, EditableBot, Json, Path, Router, StatusCode, get, post, put};
use tanuki::prelude::*;
use tanuki::schema::connection::{
    BotConnectionDetail, BotConnectionUpdate, ConnectionCreate, ConnectionDetail, ConnectionListItem,
    ConnectionName, ConnectionPatch, ConnectionTypeListItem, PluginName,
};
use tanuki::services::{Bots, Connections};

pub fn router() -> Router {
    Router::new()
        .route("/connections/types", get(list_connection_types))
        .route("/connections", get(list_connections).post(create_connection))
        .route(
            "/connections/{plugin}/{name}",
            get(read_connection).patch(update_connection).delete(delete_connection),
        )
        .route("/connections/{plugin}/{name}/check", post(check_connection))
        .route("/bots/{name}/connections", get(list_bot_connections))
        .route("/bots/{name}/connections/{plugin}", put(put_bot_connection).delete(delete_bot_connection))
}

async fn list_connection_types(
    _admin: AdminUser,
    connections: Dep<dyn Connections>,
) -> Json<Vec<ConnectionTypeListItem>> {
    Json(connections.list_types())
}

async fn list_connections(
    _admin: AdminUser,
    connections: Dep<dyn Connections>,
    db: Db,
) -> Result<Json<Vec<ConnectionListItem>>> {
    let found = connections.list().await?;
    db.commit().await?;
    Ok(Json(found))
}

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

async fn check_connection(
    _admin: AdminUser,
    Path((plugin, name)): Path<(PluginName, ConnectionName)>,
    connections: Dep<dyn Connections>,
) -> Result<StatusCode> {
    connections.check(&plugin, &name).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn list_bot_connections(
    bot: EditableBot,
    connections: Dep<dyn Connections>,
    db: Db,
) -> Result<Json<Vec<BotConnectionDetail>>> {
    let found = connections.list_for_bot(&bot).await?;
    db.commit().await?;
    Ok(Json(found))
}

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
