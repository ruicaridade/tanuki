use chrono::{DateTime, Utc};
use sqlx::{query, query_as, query_scalar};
use tanuki::Result;
use tanuki::db::Db;
use tanuki::events::MessageFile;
use uuid::Uuid;

pub async fn create_message_file(db: &Db, bot_id: Uuid, file: &MessageFile, content: &[u8]) -> Result {
    query!(
        "INSERT INTO message_files (id, bot_id, name, content) VALUES ($1, $2, $3, $4)",
        file.id,
        bot_id,
        file.name,
        content
    )
    .execute(db)
    .await?;
    Ok(())
}

pub struct WaitingFiles {
    pub count: i64,
    pub bytes: i64,
}

pub async fn get_waiting_files(db: &Db, bot_id: Uuid) -> Result<WaitingFiles> {
    let query = query_as!(
        WaitingFiles,
        r#"SELECT count(*) AS "count!", coalesce(sum(octet_length(content)), 0)::bigint AS "bytes!"
        FROM message_files WHERE bot_id = $1"#,
        bot_id
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn find_message_file(db: &Db, file_id: Uuid) -> Result<Option<Vec<u8>>> {
    let query = query_scalar!("SELECT content FROM message_files WHERE id = $1", file_id);
    Ok(query.fetch_optional(db).await?)
}

pub async fn delete_message_files(db: &Db, file_ids: &[Uuid]) -> Result {
    query!("DELETE FROM message_files WHERE id = ANY($1)", file_ids).execute(db).await?;
    Ok(())
}

pub async fn delete_lost_message_files(db: &Db, before: DateTime<Utc>) -> Result {
    query!("DELETE FROM message_files WHERE created_at < $1", before).execute(db).await?;
    Ok(())
}
