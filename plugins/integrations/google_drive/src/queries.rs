use sqlx::types::Json;
use sqlx::{PgExecutor, query, query_as, query_scalar};
use tanuki_plugin::protocol::PluginEvent;
use uuid::Uuid;

use crate::models::{FileStates, Report, Snapshot};

type Result<T = ()> = sqlx::Result<T>;

pub async fn list_snapshot_connection_ids(db: impl PgExecutor<'_>) -> Result<Vec<Uuid>> {
    query_scalar!("SELECT DISTINCT connection_id FROM google_drive_snapshots").fetch_all(db).await
}

pub async fn list_snapshots(db: impl PgExecutor<'_>, connection_id: Uuid) -> Result<Vec<Snapshot>> {
    let query = query_as!(
        Snapshot,
        r#"SELECT target_id, checked_at, subscription_ids, files AS "files: _"
        FROM google_drive_snapshots WHERE connection_id = $1"#,
        connection_id
    );
    query.fetch_all(db).await
}

pub async fn update_snapshot(db: impl PgExecutor<'_>, connection_id: Uuid, snapshot: Snapshot) -> Result {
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

pub async fn delete_snapshots(db: impl PgExecutor<'_>, connection_id: Uuid, keep: &[String]) -> Result {
    let query = query!(
        "DELETE FROM google_drive_snapshots WHERE connection_id = $1 AND target_id <> ALL($2)",
        connection_id,
        keep
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn find_report(db: impl PgExecutor<'_>, connection_id: Uuid) -> Result<Option<Report>> {
    let query = query_as!(
        Report,
        r#"SELECT operation_id, events AS "events: _" FROM google_drive_reports WHERE connection_id = $1"#,
        connection_id
    );
    query.fetch_optional(db).await
}

pub async fn update_report(
    db: impl PgExecutor<'_>,
    connection_id: Uuid,
    previous: Option<Uuid>,
    report: &Report,
) -> Result<bool> {
    let query = query!(
        "INSERT INTO google_drive_reports (connection_id, operation_id, events)
        VALUES ($1, $2, $3)
        ON CONFLICT (connection_id) DO UPDATE SET
            operation_id = excluded.operation_id,
            events = excluded.events
        WHERE google_drive_reports.operation_id = $4",
        connection_id,
        report.operation_id,
        &report.events as &Json<Vec<PluginEvent>>,
        previous
    );
    Ok(query.execute(db).await?.rows_affected() == 1)
}

pub async fn delete_report(db: impl PgExecutor<'_>, connection_id: Uuid) -> Result {
    query!("DELETE FROM google_drive_reports WHERE connection_id = $1", connection_id).execute(db).await?;
    Ok(())
}
