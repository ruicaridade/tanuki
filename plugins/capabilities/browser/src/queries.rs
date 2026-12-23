use sqlx::{query, query_scalar};
use tanuki::prelude::*;

pub async fn find_browser_id(db: &Db, session_id: &str) -> Result<Option<String>> {
    let query = query_scalar!("SELECT browser_id FROM browser_sessions WHERE session_id = $1", session_id);
    Ok(query.fetch_optional(db).await?)
}

pub async fn update_browser_id(db: &Db, session_id: &str, bot_id: Uuid, browser_id: &str) -> Result {
    let query = query!(
        "INSERT INTO browser_sessions (session_id, bot_id, browser_id)
        VALUES ($1, $2, $3)
        ON CONFLICT (session_id) DO UPDATE SET browser_id = excluded.browser_id, updated_at = now()",
        session_id,
        bot_id,
        browser_id
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_browser_sessions(db: &Db, bot_id: Uuid) -> Result {
    query!("DELETE FROM browser_sessions WHERE bot_id = $1", bot_id).execute(db).await?;
    Ok(())
}
