use chrono::{DateTime, Utc};
use sqlx::query;
use tanuki::Result;
use tanuki::db::Db;

pub async fn delete_turn_activities(db: &Db, before: DateTime<Utc>) -> Result {
    query!("DELETE FROM turn_activities WHERE updated_at < $1", before).execute(db).await?;
    Ok(())
}
