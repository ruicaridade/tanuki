use sqlx::{query, query_as, query_scalar};
use tanuki::Result;
use tanuki::db::Db;
use tanuki::schema::access::{BotAccessLevel, BotGrantListItem};
use uuid::Uuid;

pub struct BotLevel {
    pub bot_id: Uuid,
    pub level: BotAccessLevel,
}

pub async fn find_bot_level(db: &Db, bot_id: Uuid, user_id: Uuid) -> Result<Option<BotAccessLevel>> {
    let query = query_scalar!(
        r#"SELECT level AS "level: BotAccessLevel" FROM bot_grants WHERE bot_id = $1 AND user_id = $2"#,
        bot_id,
        user_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn count_self_granted_bots(db: &Db, user_id: Uuid) -> Result<i64> {
    let query = query_scalar!(
        r#"SELECT count(*) AS "count!" FROM bot_grants
        WHERE user_id = $1 AND granted_by = $1 AND level = 'OWNER'"#,
        user_id
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn list_bot_levels(db: &Db, user_id: Uuid) -> Result<Vec<BotLevel>> {
    let query = query_as!(
        BotLevel,
        r#"SELECT bot_id, level AS "level: _" FROM bot_grants WHERE user_id = $1"#,
        user_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_bot_grants(db: &Db, bot_id: Uuid) -> Result<Vec<BotGrantListItem>> {
    let query = query_as!(
        BotGrantListItem,
        r#"SELECT users.email, grants.level AS "level: _", granters.email AS "granted_by?", grants.created_at
        FROM bot_grants AS grants
            JOIN users ON users.id = grants.user_id
            LEFT JOIN users AS granters ON granters.id = grants.granted_by
        WHERE grants.bot_id = $1 ORDER BY grants.created_at"#,
        bot_id
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn list_bot_owner_emails(db: &Db, bot_id: Uuid) -> Result<Vec<String>> {
    let query = query_scalar!(
        "SELECT users.email FROM bot_grants JOIN users ON users.id = bot_grants.user_id
        WHERE bot_grants.bot_id = $1 AND bot_grants.level = $2 ORDER BY users.email",
        bot_id,
        BotAccessLevel::Owner as _
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn lock_bot_owners(db: &Db, bot_id: Uuid) -> Result {
    let query = query_scalar!(
        "SELECT id FROM bot_grants WHERE bot_id = $1 AND level = $2 ORDER BY id FOR UPDATE",
        bot_id,
        BotAccessLevel::Owner as _
    );
    query.fetch_all(db).await?;
    Ok(())
}

pub async fn create_bot_grant(
    db: &Db,
    bot_id: Uuid,
    user_id: Uuid,
    level: BotAccessLevel,
    granted_by: Option<Uuid>,
) -> Result {
    let query = query!(
        "INSERT INTO bot_grants (id, bot_id, user_id, level, granted_by) VALUES ($1, $2, $3, $4, $5)",
        Uuid::now_v7(),
        bot_id,
        user_id,
        level as _,
        granted_by
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_bot_grant(
    db: &Db,
    bot_id: Uuid,
    user_id: Uuid,
    level: BotAccessLevel,
    granted_by: Option<Uuid>,
) -> Result {
    let query = query!(
        "UPDATE bot_grants SET level = $3, granted_by = $4, updated_at = now()
        WHERE bot_id = $1 AND user_id = $2",
        bot_id,
        user_id,
        level as _,
        granted_by
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn delete_bot_grant(db: &Db, bot_id: Uuid, user_id: Uuid) -> Result {
    query!("DELETE FROM bot_grants WHERE bot_id = $1 AND user_id = $2", bot_id, user_id).execute(db).await?;
    Ok(())
}
