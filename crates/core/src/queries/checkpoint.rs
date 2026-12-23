use sqlx::{query, query_as};
use tanuki::Result;
use tanuki::db::Db;
use tanuki::queries::checkpoint::Checkpoint;
use uuid::Uuid;

pub async fn find_uncertain_checkpoint(db: &Db, request_id: Uuid) -> Result<Option<Checkpoint>> {
    let query = query_as!(
        Checkpoint,
        "SELECT step, result, operation_id FROM turn_checkpoints
        WHERE request_id = $1 AND result IS NULL LIMIT 1",
        request_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn delete_checkpoints(db: &Db, request_id: Uuid) -> Result {
    query!("DELETE FROM turn_checkpoints WHERE request_id = $1", request_id).execute(db).await?;
    Ok(())
}
