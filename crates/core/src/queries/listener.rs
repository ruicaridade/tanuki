use chrono::{DateTime, Utc};
use sqlx::{query, query_as};
use tanuki::Result;
use tanuki::db::{Db, storable_text};
use uuid::Uuid;

#[derive(Clone, Debug)]
pub struct PluginListener {
    pub plugin: String,
    pub connected_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub last_error_at: Option<DateTime<Utc>>,
}

pub async fn list_listeners(db: &Db) -> Result<Vec<PluginListener>> {
    let query = query_as!(
        PluginListener,
        "SELECT plugin, CASE WHEN held_until > now() THEN connected_at END AS connected_at,
            last_error, last_error_at
        FROM plugin_listeners ORDER BY plugin"
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn find_listener(db: &Db, plugin: &str) -> Result<Option<PluginListener>> {
    let query = query_as!(
        PluginListener,
        "SELECT plugin, CASE WHEN held_until > now() THEN connected_at END AS connected_at,
            last_error, last_error_at
        FROM plugin_listeners WHERE plugin = $1",
        plugin
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn create_listener(db: &Db, plugin: &str, listener_id: Uuid, seconds: f64) -> Result<bool> {
    let query = query!(
        "INSERT INTO plugin_listeners (plugin, listener_id, held_until)
        VALUES ($1, $2, now() + make_interval(secs => $3))
        ON CONFLICT (plugin) DO UPDATE
        SET listener_id = excluded.listener_id, held_until = excluded.held_until, connected_at = NULL
        WHERE plugin_listeners.held_until IS NULL OR plugin_listeners.held_until <= now()",
        plugin,
        listener_id,
        seconds
    );
    Ok(query.execute(db).await?.rows_affected() > 0)
}

pub async fn update_listener_hold(db: &Db, plugin: &str, listener_id: Uuid, seconds: f64) -> Result<bool> {
    let query = query!(
        "UPDATE plugin_listeners
        SET held_until = now() + make_interval(secs => $3)
        WHERE plugin = $1 AND listener_id = $2 AND held_until > now()",
        plugin,
        listener_id,
        seconds
    );
    Ok(query.execute(db).await?.rows_affected() > 0)
}

pub async fn update_listener_connected(db: &Db, plugin: &str, listener_id: Uuid) -> Result {
    let query = query!(
        "UPDATE plugin_listeners SET connected_at = now() WHERE plugin = $1 AND listener_id = $2",
        plugin,
        listener_id
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_listener_error(db: &Db, plugin: &str, listener_id: Uuid, error: &str) -> Result {
    let query = query!(
        "UPDATE plugin_listeners SET last_error = $3, last_error_at = now()
        WHERE plugin = $1 AND listener_id = $2",
        plugin,
        listener_id,
        &*storable_text(error)
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_listener_hold(db: &Db, plugin: &str, listener_id: Uuid) -> Result {
    let query = query!(
        "UPDATE plugin_listeners SET listener_id = NULL, held_until = NULL, connected_at = NULL
        WHERE plugin = $1 AND listener_id = $2",
        plugin,
        listener_id
    );
    query.execute(db).await?;
    Ok(())
}
