use sqlx::types::Json;
use sqlx::{query, query_as, query_scalar};
use tanuki::Result;
use tanuki::db::Db;
use tanuki::models::Bot;
use tanuki::schema::avatar::BotAvatar;
use tanuki::schema::bot::BotConfig;
use uuid::Uuid;

pub use tanuki::queries::bot::*;

#[derive(Clone, Debug, PartialEq)]
pub struct BotDefinition {
    pub name: String,
    pub display_name: String,
    pub description: String,
    pub soul: String,
    pub model_id: Option<String>,
    pub tools: Vec<String>,
    pub config: BotConfig,
    pub avatar: BotAvatar,
    pub can_join_teams: bool,
}

pub async fn exists_bot(db: &Db, name: &str) -> Result<bool> {
    let query = query_scalar!(r#"SELECT EXISTS (SELECT 1 FROM bots WHERE name = $1) AS "exists!""#, name);
    Ok(query.fetch_one(db).await?)
}

pub async fn exists_bot_for_update(db: &Db, bot_id: Uuid) -> Result<bool> {
    let query = query_scalar!("SELECT id FROM bots WHERE id = $1 FOR NO KEY UPDATE", bot_id);
    Ok(query.fetch_optional(db).await?.is_some())
}

pub async fn count_created_bots(db: &Db, user_id: Uuid) -> Result<i64> {
    let query = query_scalar!(r#"SELECT count(*) AS "count!" FROM bots WHERE created_by = $1"#, user_id);
    Ok(query.fetch_one(db).await?)
}

pub async fn create_bot(db: &Db, definition: &BotDefinition, created_by: Uuid) -> Result<Bot> {
    let query = query_as!(
        Bot,
        r#"INSERT INTO bots
            (id, name, display_name, description, soul, model_id, tools, config, avatar, created_by, can_join_teams)
        VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11)
        RETURNING id, name, display_name, description, soul, model_id,
            tools AS "tools: _", config AS "config: _", avatar AS "avatar: _",
            open_to_everyone, can_join_teams, created_at, updated_at"#,
        Uuid::now_v7(),
        definition.name,
        definition.display_name,
        definition.description,
        definition.soul,
        definition.model_id,
        Json(&definition.tools) as _,
        Json(&definition.config) as _,
        Json(&definition.avatar) as _,
        created_by,
        definition.can_join_teams
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn update_bot(db: &Db, bot_id: Uuid, definition: &BotDefinition) -> Result<Bot> {
    let query = query_as!(
        Bot,
        r#"UPDATE bots
        SET name = $2, display_name = $3, description = $4, soul = $5, model_id = $6,
            tools = $7, config = $8, avatar = $9, can_join_teams = $10, updated_at = now()
        WHERE id = $1
        RETURNING id, name, display_name, description, soul, model_id,
            tools AS "tools: _", config AS "config: _", avatar AS "avatar: _",
            open_to_everyone, can_join_teams, created_at, updated_at"#,
        bot_id,
        definition.name,
        definition.display_name,
        definition.description,
        definition.soul,
        definition.model_id,
        Json(&definition.tools) as _,
        Json(&definition.config) as _,
        Json(&definition.avatar) as _,
        definition.can_join_teams
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn update_openness(db: &Db, bot_id: Uuid, open_to_everyone: bool) -> Result<Bot> {
    let query = query_as!(
        Bot,
        r#"UPDATE bots SET open_to_everyone = $2, updated_at = now()
        WHERE id = $1
        RETURNING id, name, display_name, description, soul, model_id,
            tools AS "tools: _", config AS "config: _", avatar AS "avatar: _",
            open_to_everyone, can_join_teams, created_at, updated_at"#,
        bot_id,
        open_to_everyone
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn delete_bot(db: &Db, bot_id: Uuid) -> Result {
    query!("DELETE FROM bots WHERE id = $1", bot_id).execute(db).await?;
    Ok(())
}

pub async fn list_joinable_bots_for_update(db: &Db, bot_ids: &[Uuid]) -> Result<Vec<Uuid>> {
    let query = query_scalar!(
        "SELECT id FROM bots WHERE id = ANY($1) AND can_join_teams ORDER BY id FOR NO KEY UPDATE",
        bot_ids
    );
    Ok(query.fetch_all(db).await?)
}
