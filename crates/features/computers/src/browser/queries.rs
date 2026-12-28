use chrono::{DateTime, Utc};
use sqlx::{query, query_as, query_scalar};
use tanuki::prelude::*;

use crate::browser::models::{Control, HelpRequest, HelpState, Viewer};

pub async fn lock_browser(db: &Db, bot_id: Uuid) -> Result {
    let query =
        query!("SELECT pg_advisory_xact_lock(hashtextextended($1::text, 0))", format!("browser:{bot_id}"));
    query.execute(db).await?;
    Ok(())
}

pub async fn count_viewers(db: &Db, bot_id: Uuid) -> Result<i64> {
    let query = query_scalar!(
        r#"SELECT count(*) AS "count!" FROM computers_viewers WHERE bot_id = $1 AND until > now()"#,
        bot_id
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn create_viewer(db: &Db, viewer: Viewer, ticket: &str, until: DateTime<Utc>) -> Result {
    let query = query!(
        "INSERT INTO computers_viewers (id, bot_id, user_id, ticket, until) VALUES ($1, $2, $3, $4, $5)",
        viewer.id,
        viewer.bot_id,
        viewer.user_id,
        ticket,
        until
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_opened(db: &Db, ticket: &str, until: DateTime<Utc>) -> Result<Option<Viewer>> {
    let query = query_as!(
        Viewer,
        "UPDATE computers_viewers SET opened = true, until = $2
        WHERE ticket = $1 AND NOT opened AND until > now()
        RETURNING id, bot_id, user_id",
        ticket,
        until
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn update_viewer(db: &Db, viewer_id: Uuid, until: DateTime<Utc>) -> Result<bool> {
    let query = query!("UPDATE computers_viewers SET until = $2 WHERE id = $1", viewer_id, until);
    Ok(query.execute(db).await?.rows_affected() > 0)
}

pub async fn delete_viewer(db: &Db, viewer_id: Uuid) -> Result {
    query!("DELETE FROM computers_viewers WHERE id = $1", viewer_id).execute(db).await?;
    Ok(())
}

pub async fn delete_expired_viewers(db: &Db) -> Result {
    query!("DELETE FROM computers_viewers WHERE until < now()").execute(db).await?;
    Ok(())
}

pub async fn find_control(db: &Db, bot_id: Uuid) -> Result<Option<Control>> {
    let query =
        query_as!(Control, "SELECT viewer_id, returned FROM computers_control WHERE bot_id = $1", bot_id);
    Ok(query.fetch_optional(db).await?)
}

pub async fn save_control(db: &Db, viewer: Viewer, until: DateTime<Utc>) -> Result<bool> {
    let query = query!(
        "INSERT INTO computers_control AS held (bot_id, user_id, viewer_id, until) VALUES ($1, $2, $3, $4)
        ON CONFLICT (bot_id) DO UPDATE
        SET user_id = excluded.user_id, viewer_id = excluded.viewer_id, until = excluded.until,
            returned = false
        WHERE held.returned OR held.user_id = excluded.user_id",
        viewer.bot_id,
        viewer.user_id,
        viewer.id,
        until
    );
    Ok(query.execute(db).await?.rows_affected() > 0)
}

pub async fn extend_control(db: &Db, viewer_id: Uuid, until: DateTime<Utc>) -> Result {
    let query = query!(
        "UPDATE computers_control SET until = $2 WHERE viewer_id = $1 AND NOT returned AND until > now()",
        viewer_id,
        until
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_returned(db: &Db, viewer: Viewer) -> Result<bool> {
    let query = query!(
        "UPDATE computers_control SET returned = true WHERE bot_id = $1 AND viewer_id = $2 AND NOT returned",
        viewer.bot_id,
        viewer.id
    );
    Ok(query.execute(db).await?.rows_affected() > 0)
}

pub async fn update_lapsed(db: &Db, bot_id: Uuid) -> Result<Option<Uuid>> {
    let query = query_scalar!(
        "UPDATE computers_control SET returned = true WHERE bot_id = $1 AND NOT returned AND until < now()
        RETURNING user_id",
        bot_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn list_lapsed(db: &Db) -> Result<Vec<Uuid>> {
    let query = query_scalar!("SELECT bot_id FROM computers_control WHERE NOT returned AND until < now()");
    Ok(query.fetch_all(db).await?)
}

pub async fn delete_returned(db: &Db, bot_id: Uuid) -> Result {
    query!("DELETE FROM computers_control WHERE bot_id = $1 AND returned", bot_id).execute(db).await?;
    Ok(())
}

pub async fn find_help(db: &Db, turn_id: Uuid) -> Result<Option<HelpRequest>> {
    let query = query_as!(
        HelpRequest,
        r#"SELECT id, bot_id, turn_id, workflow_id, reason, state AS "state: HelpState", created_at
        FROM computers_help WHERE turn_id = $1"#,
        turn_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn list_waiting_help(db: &Db, bot_id: Uuid) -> Result<Vec<HelpRequest>> {
    let query = query_as!(
        HelpRequest,
        r#"SELECT id, bot_id, turn_id, workflow_id, reason, state AS "state: HelpState", created_at
        FROM computers_help WHERE bot_id = $1 AND state = 'WAITING' ORDER BY created_at"#,
        bot_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn create_help(db: &Db, help: &HelpRequest, expires_at: DateTime<Utc>) -> Result {
    let query = query!(
        "INSERT INTO computers_help (id, bot_id, turn_id, workflow_id, reason, expires_at)
        VALUES ($1, $2, $3, $4, $5, $6)",
        help.id,
        help.bot_id,
        help.turn_id,
        help.workflow_id,
        help.reason,
        expires_at
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_help(db: &Db, bot_id: Uuid, state: HelpState) -> Result<Vec<HelpRequest>> {
    let query = query_as!(
        HelpRequest,
        r#"UPDATE computers_help SET state = $2 WHERE bot_id = $1 AND state = 'WAITING'
        RETURNING id, bot_id, turn_id, workflow_id, reason, state AS "state: HelpState", created_at"#,
        bot_id,
        state as _
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn update_expired_help(db: &Db) -> Result<Vec<HelpRequest>> {
    let query = query_as!(
        HelpRequest,
        r#"UPDATE computers_help SET state = 'EXPIRED'
        WHERE state = 'WAITING' AND expires_at < now() AND NOT EXISTS (
            SELECT FROM computers_control AS held WHERE held.bot_id = computers_help.bot_id AND NOT held.returned
        )
        RETURNING id, bot_id, turn_id, workflow_id, reason, state AS "state: HelpState", created_at"#
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn delete_help(db: &Db, turn_id: Uuid) -> Result {
    query!("DELETE FROM computers_help WHERE turn_id = $1", turn_id).execute(db).await?;
    Ok(())
}

pub async fn delete_browser(db: &Db, bot_id: Uuid) -> Result {
    query!("DELETE FROM computers_viewers WHERE bot_id = $1", bot_id).execute(db).await?;
    query!("DELETE FROM computers_control WHERE bot_id = $1", bot_id).execute(db).await?;
    query!("DELETE FROM computers_help WHERE bot_id = $1", bot_id).execute(db).await?;
    Ok(())
}
