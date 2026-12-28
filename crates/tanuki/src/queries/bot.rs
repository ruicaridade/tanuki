use sqlx::query_as;
use uuid::Uuid;

use crate::db::Db;
use crate::error::Result;
use crate::models::Bot;

pub async fn find_bot(db: &Db, name: &str) -> Result<Option<Bot>> {
    let query = query_as!(
        Bot,
        r#"SELECT id, name, display_name, description, soul, model_id,
                tools AS "tools: _", config AS "config: _", avatar AS "avatar: _",
                open_to_everyone, can_join_teams, created_at, updated_at
        FROM bots WHERE name = $1"#,
        name
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn find_bot_by_id(db: &Db, bot_id: Uuid) -> Result<Option<Bot>> {
    let query = query_as!(
        Bot,
        r#"SELECT id, name, display_name, description, soul, model_id,
                tools AS "tools: _", config AS "config: _", avatar AS "avatar: _",
                open_to_everyone, can_join_teams, created_at, updated_at
        FROM bots WHERE id = $1"#,
        bot_id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn get_bot_by_id(db: &Db, bot_id: Uuid) -> Result<Bot> {
    find_bot_by_id(db, bot_id).await?.ok_or_else(|| sqlx::Error::RowNotFound.into())
}

pub async fn list_bots(db: &Db) -> Result<Vec<Bot>> {
    let query = query_as!(
        Bot,
        r#"SELECT id, name, display_name, description, soul, model_id,
                tools AS "tools: _", config AS "config: _", avatar AS "avatar: _",
                open_to_everyone, can_join_teams, created_at, updated_at
        FROM bots ORDER BY name"#
    );
    Ok(query.fetch_all(db).await?)
}
