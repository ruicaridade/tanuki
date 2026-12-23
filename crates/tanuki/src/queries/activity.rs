use sqlx::query;
use sqlx::types::Json;
use uuid::Uuid;

use crate::db::Db;
use crate::error::Result;
use crate::protocol::TurnActivity;

pub async fn update_turn_activity(db: &Db, request_id: Uuid, activity: &TurnActivity) -> Result {
    query!(
        "INSERT INTO turn_activities (request_id, activity) VALUES ($1, $2)
        ON CONFLICT (request_id) DO UPDATE SET activity = excluded.activity, updated_at = now()",
        request_id,
        Json(activity) as _
    )
    .execute(db)
    .await?;
    Ok(())
}
