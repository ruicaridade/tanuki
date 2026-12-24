use sqlx::{query, query_scalar};
use tanuki::Result;
use tanuki::db::Db;
use uuid::Uuid;

pub async fn list_expert_ids(db: &Db, bot_id: Uuid) -> Result<Vec<Uuid>> {
    let query = query_scalar!("SELECT expert_id FROM bot_experts WHERE bot_id = $1", bot_id);
    Ok(query.fetch_all(db).await?)
}

pub async fn create_experts(db: &Db, bot_id: Uuid, expert_ids: &[Uuid]) -> Result {
    let query = query!(
        "INSERT INTO bot_experts (bot_id, expert_id) SELECT $1, unnest($2::uuid[]) ON CONFLICT DO NOTHING",
        bot_id,
        expert_ids
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_experts(db: &Db, bot_id: Uuid, expert_ids: &[Uuid]) -> Result {
    let query =
        query!("DELETE FROM bot_experts WHERE bot_id = $1 AND expert_id = ANY($2)", bot_id, expert_ids);
    query.execute(db).await?;
    Ok(())
}
