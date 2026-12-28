use sqlx::types::Json;
use sqlx::{query, query_as};
use tanuki::Result;
use tanuki::db::Db;
use tanuki::models::{Bot, BotConnection, Connection};
use tanuki::schema::JsonObject;
use tanuki::schema::connection::ConnectionListItem;
use uuid::Uuid;

pub use tanuki::queries::connection::*;

pub struct ConnectionCreate<'a> {
    pub plugin: &'a str,
    pub name: &'a str,
    pub credential: &'a str,
    pub settings: &'a JsonObject,
    pub created_by: Option<Uuid>,
}

pub async fn list_connections(db: &Db) -> Result<Vec<ConnectionListItem>> {
    let query = query_as!(
        ConnectionListItem,
        r#"SELECT connections.plugin, connections.name,
            array_remove(array_agg(bots.name ORDER BY bots.name), NULL) AS "bots!"
        FROM connections
            LEFT JOIN bot_connections AS assigned ON assigned.connection_id = connections.id
            LEFT JOIN bots ON bots.id = assigned.bot_id
        GROUP BY connections.plugin, connections.name
        ORDER BY connections.plugin, connections.name"#
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_other_connections(
    db: &Db,
    plugin: &str,
    connection_id: Uuid,
) -> Result<Vec<(String, JsonObject)>> {
    let query = query!(
        r#"SELECT name, settings AS "settings: Json<JsonObject>" FROM connections
        WHERE plugin = $1 AND id != $2 ORDER BY name"#,
        plugin,
        connection_id
    );
    let found = query.fetch_all(db).await?;
    Ok(found.into_iter().map(|connection| (connection.name, connection.settings.0)).collect())
}

pub async fn list_plugin_connections(db: &Db, plugin: &str) -> Result<Vec<Connection>> {
    let query = query_as!(
        Connection,
        r#"SELECT id, plugin, name, credential, settings AS "settings: _", created_by, created_at, updated_at
        FROM connections WHERE plugin = $1 ORDER BY name"#,
        plugin
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_plugin_assignments(db: &Db, plugin: &str) -> Result<Vec<BotConnection>> {
    let query = query_as!(
        BotConnection,
        r#"SELECT assigned.id, assigned.bot_id, assigned.plugin, assigned.settings AS "settings: _",
                assigned.assigned_by, assigned.updated_at, assigned.connection_id,
                connections.name AS connection_name, connections.credential AS connection_credential,
                connections.settings AS "connection_settings: _",
                connections.updated_at AS connection_updated_at
        FROM bot_connections AS assigned JOIN connections ON connections.id = assigned.connection_id
        WHERE assigned.plugin = $1 ORDER BY assigned.id"#,
        plugin
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn create_connection(db: &Db, connection: ConnectionCreate<'_>) -> Result<Option<Connection>> {
    let query = query_as!(
        Connection,
        r#"INSERT INTO connections (id, plugin, name, credential, settings, created_by)
        VALUES ($1, $2, $3, $4, $5, $6)
        ON CONFLICT (plugin, name) DO NOTHING
        RETURNING id, plugin, name, credential, settings AS "settings: _",
            created_by, created_at, updated_at"#,
        Uuid::now_v7(),
        connection.plugin,
        connection.name,
        connection.credential,
        Json(connection.settings) as _,
        connection.created_by
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn update_connection(
    db: &Db,
    connection_id: Uuid,
    credential: &str,
    settings: &JsonObject,
) -> Result<Connection> {
    let query = query_as!(
        Connection,
        r#"UPDATE connections
        SET credential = $2, settings = $3,
            updated_at = CASE
                WHEN (credential, settings) IS DISTINCT FROM ($2, $3) THEN now()
                ELSE updated_at
            END
        WHERE id = $1
        RETURNING id, plugin, name, credential, settings AS "settings: _",
            created_by, created_at, updated_at"#,
        connection_id,
        credential,
        Json(settings) as _
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn delete_connection(db: &Db, connection_id: Uuid) -> Result {
    query!("DELETE FROM connections WHERE id = $1", connection_id).execute(db).await?;
    Ok(())
}

pub async fn create_bot_connection(
    db: &Db,
    bot: &Bot,
    connection: &Connection,
    settings: &JsonObject,
    assigned_by: Option<Uuid>,
) -> Result<bool> {
    let query = query!(
        "INSERT INTO bot_connections (id, bot_id, connection_id, plugin, settings, assigned_by)
        VALUES ($1, $2, $3, $4, $5, $6)
        ON CONFLICT (bot_id, plugin) DO NOTHING",
        Uuid::now_v7(),
        bot.id,
        connection.id,
        connection.plugin,
        Json(settings) as _,
        assigned_by
    );
    Ok(query.execute(db).await?.rows_affected() > 0)
}

pub async fn update_bot_connection(
    db: &Db,
    bot: &Bot,
    connection: &Connection,
    settings: &JsonObject,
    assigned_by: Option<Uuid>,
) -> Result {
    let query = query!(
        "UPDATE bot_connections SET connection_id = $3, settings = $4, assigned_by = $5, updated_at = now()
        WHERE bot_id = $1 AND plugin = $2
            AND (connection_id, settings, assigned_by) IS DISTINCT FROM ($3, $4, $5)",
        bot.id,
        connection.plugin,
        connection.id,
        Json(settings) as _,
        assigned_by
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_bot_connection(db: &Db, assignment_id: Uuid) -> Result {
    query!("DELETE FROM bot_connections WHERE id = $1", assignment_id).execute(db).await?;
    Ok(())
}
