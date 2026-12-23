use sqlx::{query, query_scalar};
use tanuki::prelude::*;

pub async fn find_browser_id(db: &Db, session_id: &str, bot_id: Uuid) -> Result<Option<String>> {
    let query = query_scalar!(
        "SELECT browser_id FROM browser_sessions WHERE session_id = $1 AND bot_id = $2",
        session_id,
        bot_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn update_browser_id(db: &Db, session_id: &str, bot_id: Uuid, browser_id: &str) -> Result {
    let query = query!(
        "INSERT INTO browser_sessions (session_id, bot_id, browser_id)
        VALUES ($1, $2, $3)
        ON CONFLICT (session_id) DO UPDATE
        SET bot_id = excluded.bot_id, browser_id = excluded.browser_id, updated_at = now()",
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

#[cfg(test)]
mod tests {
    use sqlx::PgPool;
    use tanuki_testing::Database;

    use super::*;
    use crate::MIGRATIONS;

    #[tokio::test]
    async fn a_browser_belongs_to_one_bot() {
        let database = Database::create().await;
        let pool = PgPool::connect(&database.url).await.unwrap();
        MIGRATIONS.run(&pool).await.unwrap();
        let (db, owner, other) = (Db::new(pool), Uuid::now_v7(), Uuid::now_v7());

        update_browser_id(&db, "conversation", owner, "first").await.unwrap();
        assert_eq!(find_browser_id(&db, "conversation", owner).await.unwrap().as_deref(), Some("first"));
        assert_eq!(find_browser_id(&db, "conversation", other).await.unwrap(), None);

        update_browser_id(&db, "conversation", other, "second").await.unwrap();
        assert_eq!(find_browser_id(&db, "conversation", owner).await.unwrap(), None);
        assert_eq!(find_browser_id(&db, "conversation", other).await.unwrap().as_deref(), Some("second"));
    }
}
