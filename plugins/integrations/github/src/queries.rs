use sqlx::{Error, PgExecutor, query};
use uuid::Uuid;

pub async fn update_setup(db: impl PgExecutor<'_>, bot_id: Uuid, id: Uuid) -> Result<(), Error> {
    let query = query!(
        "INSERT INTO github_setups (bot_id, id) VALUES ($1, $2)
        ON CONFLICT (bot_id) DO UPDATE SET id = excluded.id, created_at = now()",
        bot_id,
        id
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_setup(db: impl PgExecutor<'_>, bot_id: Uuid, id: Uuid) -> Result<bool, Error> {
    let query = query!("DELETE FROM github_setups WHERE bot_id = $1 AND id = $2", bot_id, id);
    Ok(query.execute(db).await?.rows_affected() > 0)
}

pub async fn delete_bot_setup(db: impl PgExecutor<'_>, bot_id: Uuid) -> Result<(), Error> {
    query!("DELETE FROM github_setups WHERE bot_id = $1", bot_id).execute(db).await?;
    Ok(())
}
