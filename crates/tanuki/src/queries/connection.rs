use sqlx::{query_as, query_scalar};
use uuid::Uuid;

use crate::db::Db;
use crate::error::Result;
use crate::models::{BotConnection, Connection};

pub async fn find_connection(db: &Db, plugin: &str, name: &str) -> Result<Option<Connection>> {
    let query = query_as!(
        Connection,
        r#"SELECT id, plugin, name, credential, settings AS "settings: _", created_by, created_at, updated_at
        FROM connections WHERE plugin = $1 AND name = $2"#,
        plugin,
        name
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn find_bot_connection(db: &Db, bot_id: Uuid, plugin: &str) -> Result<Option<BotConnection>> {
    let query = query_as!(
        BotConnection,
        r#"SELECT assigned.id, assigned.bot_id, assigned.plugin, assigned.settings AS "settings: _",
                assigned.assigned_by, assigned.updated_at, assigned.connection_id,
                connections.name AS connection_name, connections.credential AS connection_credential,
                connections.settings AS "connection_settings: _",
                connections.updated_at AS connection_updated_at
        FROM bot_connections AS assigned JOIN connections ON connections.id = assigned.connection_id
        WHERE assigned.bot_id = $1 AND assigned.plugin = $2"#,
        bot_id,
        plugin
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn list_bot_connections(db: &Db, bot_id: Uuid) -> Result<Vec<BotConnection>> {
    let query = query_as!(
        BotConnection,
        r#"SELECT assigned.id, assigned.bot_id, assigned.plugin, assigned.settings AS "settings: _",
                assigned.assigned_by, assigned.updated_at, assigned.connection_id,
                connections.name AS connection_name, connections.credential AS connection_credential,
                connections.settings AS "connection_settings: _",
                connections.updated_at AS connection_updated_at
        FROM bot_connections AS assigned JOIN connections ON connections.id = assigned.connection_id
        WHERE assigned.bot_id = $1 ORDER BY assigned.plugin"#,
        bot_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_bot_plugins(db: &Db, bot_id: Uuid) -> Result<Vec<String>> {
    let query = query_scalar!("SELECT plugin FROM bot_connections WHERE bot_id = $1", bot_id);
    Ok(query.fetch_all(db).await?)
}

pub async fn list_connected_bot_names(db: &Db, connection_id: Uuid) -> Result<Vec<String>> {
    let query = query_scalar!(
        "SELECT bots.name FROM bots JOIN bot_connections AS assigned ON assigned.bot_id = bots.id
        WHERE assigned.connection_id = $1 ORDER BY bots.name",
        connection_id
    );
    Ok(query.fetch_all(db).await?)
}
