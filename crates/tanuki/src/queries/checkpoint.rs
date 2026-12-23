use sqlx::{query, query_as, query_scalar};
use uuid::Uuid;

use crate::db::{Db, storable_text};
use crate::error::Result;

pub struct Checkpoint {
    pub step: String,
    pub result: Option<String>,
    pub operation_id: Option<Uuid>,
}

pub async fn list_checkpoints(db: &Db, request_id: Uuid) -> Result<Vec<Checkpoint>> {
    let query = query_as!(
        Checkpoint,
        "SELECT step, result, operation_id FROM turn_checkpoints WHERE request_id = $1",
        request_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_approval_steps(db: &Db, request_id: Uuid) -> Result<Vec<String>> {
    let query = query_scalar!("SELECT step FROM tool_approvals WHERE request_id = $1", request_id);
    Ok(query.fetch_all(db).await?)
}

pub async fn create_checkpoint(
    db: &Db,
    request_id: Uuid,
    step: &str,
    result: Option<&str>,
    operation_id: Option<Uuid>,
) -> Result {
    let result = result.map(storable_text);
    query!(
        "INSERT INTO turn_checkpoints (request_id, step, result, operation_id) VALUES ($1, $2, $3, $4)",
        request_id,
        step,
        result.as_deref(),
        operation_id
    )
    .execute(db)
    .await?;
    Ok(())
}

pub async fn update_checkpoint(db: &Db, request_id: Uuid, step: &str, result: &str) -> Result {
    query!(
        "UPDATE turn_checkpoints SET result = $3 WHERE request_id = $1 AND step = $2",
        request_id,
        step,
        &storable_text(result)
    )
    .execute(db)
    .await?;
    Ok(())
}
