use chrono::{DateTime, Utc};
use sqlx::{query, query_as};
use tanuki::Result;
use tanuki::db::Db;
use uuid::Uuid;

pub struct BotStatus {
    pub bot_id: Uuid,
    pub memory_actor_id: String,
    pub conversation_key: String,
    pub text: String,
    pub updated_at: DateTime<Utc>,
}

pub async fn update_status(db: &Db, status: &BotStatus) -> Result {
    let query = query!(
        "INSERT INTO bot_statuses (bot_id, memory_actor_id, conversation_key, text, updated_at)
        VALUES ($1, $2, $3, $4, $5)
        ON CONFLICT (bot_id, memory_actor_id) DO UPDATE
        SET conversation_key = excluded.conversation_key, text = excluded.text,
            updated_at = excluded.updated_at",
        status.bot_id,
        status.memory_actor_id,
        status.conversation_key,
        status.text,
        status.updated_at
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn list_latest_statuses(
    db: &Db,
    bot_ids: &[Uuid],
    memory_actor_ids: &[String],
) -> Result<Vec<BotStatus>> {
    let query = query_as!(
        BotStatus,
        "SELECT DISTINCT ON (bot_id) * FROM bot_statuses
        WHERE bot_id = ANY($1) AND memory_actor_id = ANY($2)
        ORDER BY bot_id, updated_at DESC",
        bot_ids,
        memory_actor_ids
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn delete_statuses(db: &Db, memory_actor_id: &str, conversation_prefix: &str) -> Result {
    let query = query!(
        "DELETE FROM bot_statuses WHERE memory_actor_id = $1 AND starts_with(conversation_key, $2)",
        memory_actor_id,
        conversation_prefix
    );
    query.execute(db).await?;
    Ok(())
}
