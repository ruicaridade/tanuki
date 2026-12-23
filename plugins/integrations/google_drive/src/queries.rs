use chrono::{DateTime, Utc};
use sqlx::types::Json;
use sqlx::{query, query_as, query_scalar};
use tanuki::models::Connection;
use tanuki::prelude::*;

use crate::NAME;
use crate::models::{FileStates, Snapshot, Watcher};
use crate::schema::GoogleDriveNotifications;

pub async fn find_connection(db: &Db, connection_id: Uuid) -> Result<Option<Connection>> {
    let query = query_as!(
        Connection,
        r#"SELECT id, plugin, name, credential, settings AS "settings: _", created_by, created_at, updated_at
        FROM connections WHERE plugin = $1 AND id = $2"#,
        NAME,
        connection_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn list_pushed_connections(db: &Db, subscription: &str) -> Result<Vec<Connection>> {
    let query = query_as!(
        Connection,
        r#"SELECT id, plugin, name, credential, settings AS "settings: _", created_by, created_at, updated_at
        FROM connections WHERE plugin = $1 AND settings #>> '{notifications,subscription}' = $2"#,
        NAME,
        subscription
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_pushed_connection_ids(db: &Db) -> Result<Vec<Uuid>> {
    let query = query_scalar!(
        "SELECT id FROM connections WHERE plugin = $1 AND settings #>> '{notifications,topic}' IS NOT NULL",
        NAME
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_polled_connection_ids(
    db: &Db,
    event_types: &[&str],
    now: DateTime<Utc>,
) -> Result<Vec<Uuid>> {
    let query = query_scalar!(
        r#"SELECT connections.id AS "id!" FROM connections
        JOIN bot_connections ON bot_connections.connection_id = connections.id
        JOIN subscriptions ON subscriptions.bot_id = bot_connections.bot_id
        WHERE connections.plugin = $1
            AND connections.settings #>> '{notifications,topic}' IS NULL
            AND subscriptions.event_type = ANY($2)
            AND (subscriptions.expires_at IS NULL OR subscriptions.expires_at > $3)
        UNION
        SELECT connection_id FROM google_drive_snapshots"#,
        NAME,
        event_types as _,
        now
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn exists_shared_topic(
    db: &Db,
    connection_id: Uuid,
    notifications: &GoogleDriveNotifications,
) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (
            SELECT FROM connections
            WHERE plugin = $1 AND id <> $2 AND (
                settings #>> '{notifications,topic}' = $3
                OR settings #>> '{notifications,subscription}' = $4
            )
        ) AS "exists!""#,
        NAME,
        connection_id,
        notifications.topic.as_str(),
        notifications.subscription.as_str()
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn list_watchers(
    db: &Db,
    connection_id: Uuid,
    event_types: &[&str],
    now: DateTime<Utc>,
) -> Result<Vec<Watcher>> {
    let query = query_as!(
        Watcher,
        r#"SELECT subscriptions.id AS subscription_id, subscriptions.bot_id, subscriptions.event_type,
            subscriptions.filter AS "filter: _", subscriptions.created_at,
            assigned.settings AS "bot_settings: _", assigned.updated_at AS assigned_at
        FROM subscriptions
        JOIN bot_connections AS assigned ON assigned.bot_id = subscriptions.bot_id
        WHERE assigned.plugin = $1 AND assigned.connection_id = $2 AND subscriptions.event_type = ANY($3)
            AND (subscriptions.expires_at IS NULL OR subscriptions.expires_at > $4)
        ORDER BY subscriptions.created_at, subscriptions.id"#,
        NAME,
        connection_id,
        event_types as _,
        now
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_snapshots(db: &Db, connection_id: Uuid) -> Result<Vec<Snapshot>> {
    let query = query_as!(
        Snapshot,
        r#"SELECT target_id, checked_at, subscription_ids, files AS "files: _"
        FROM google_drive_snapshots WHERE connection_id = $1"#,
        connection_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn update_snapshot(db: &Db, connection_id: Uuid, snapshot: Snapshot) -> Result {
    let Snapshot { target_id, checked_at, subscription_ids, files } = snapshot;
    let query = query!(
        "INSERT INTO google_drive_snapshots (connection_id, target_id, checked_at, subscription_ids, files)
        VALUES ($1, $2, $3, $4, $5)
        ON CONFLICT (connection_id, target_id) DO UPDATE SET
            checked_at = excluded.checked_at,
            subscription_ids = excluded.subscription_ids,
            files = excluded.files",
        connection_id,
        target_id,
        checked_at,
        &subscription_ids,
        files as Json<FileStates>
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_snapshots(db: &Db, connection_id: Uuid, keep: &[String]) -> Result {
    let query = query!(
        "DELETE FROM google_drive_snapshots WHERE connection_id = $1 AND target_id <> ALL($2)",
        connection_id,
        keep
    );
    query.execute(db).await?;
    Ok(())
}
