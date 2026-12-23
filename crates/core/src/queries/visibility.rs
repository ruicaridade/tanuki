use sqlx::{query, query_scalar};
use tanuki::Result;
use tanuki::db::Db;

pub async fn create_narrowing(db: &Db, prefix: &str, memory_actor_id: &str) -> Result {
    let query = query!(
        "INSERT INTO narrowed_conversations (prefix, memory_actor_id) VALUES ($1, $2)
        ON CONFLICT (prefix) DO NOTHING",
        prefix,
        memory_actor_id
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn lock_narrowings(db: &Db) -> Result {
    query!("LOCK TABLE narrowed_conversations IN SHARE MODE").execute(db).await?;
    Ok(())
}

pub async fn find_narrowed_actor(db: &Db, conversation_key: &str) -> Result<Option<String>> {
    let query = query_scalar!(
        "SELECT memory_actor_id FROM narrowed_conversations WHERE starts_with($1, prefix)
        ORDER BY length(prefix) DESC LIMIT 1",
        conversation_key
    );
    Ok(query.fetch_optional(db).await?)
}
