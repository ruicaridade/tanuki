use sqlx::types::Json;
use sqlx::{query, query_as, query_scalar};
use tanuki::Result;
use tanuki::db::Db;
use tanuki::models::Model;
use tanuki::plugin::ModelOffer;
use tanuki::protocol::{ModelChoice, ThinkingLevel};

struct OfferedModels {
    runtime: String,
    pool: String,
    models: Json<Vec<ModelChoice>>,
    unlisted: bool,
}

#[derive(Clone, Debug)]
pub struct ModelDefinition {
    pub name: String,
    pub description: String,
    pub runtime: String,
    pub provider_model: String,
    pub thinking: Option<Vec<ThinkingLevel>>,
    pub default_thinking: Option<ThinkingLevel>,
}

pub async fn list_offers(db: &Db) -> Result<Vec<ModelOffer>> {
    let query = query_as!(
        OfferedModels,
        r#"SELECT runtime, pool, models AS "models: _", unlisted FROM offered_models ORDER BY runtime, pool"#
    );
    let offers = query.fetch_all(db).await?.into_iter();

    Ok(offers
        .map(|offer| ModelOffer {
            runtime: offer.runtime,
            pool: offer.pool,
            models: offer.models.0,
            unlisted: offer.unlisted,
        })
        .collect())
}

pub async fn exists_offer(db: &Db, runtime: &str) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (SELECT 1 FROM offered_models WHERE runtime = $1) AS "exists!""#,
        runtime
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn update_offer(db: &Db, offer: &ModelOffer) -> Result<bool> {
    let query = query!(
        "INSERT INTO offered_models (runtime, pool, models, unlisted) VALUES ($1, $2, $3, $4)
        ON CONFLICT (runtime, pool) DO UPDATE
        SET models = excluded.models, unlisted = excluded.unlisted, offered_at = now()
        WHERE (offered_models.models, offered_models.unlisted)
            IS DISTINCT FROM (excluded.models, excluded.unlisted)",
        offer.runtime,
        offer.pool,
        Json(&offer.models) as _,
        offer.unlisted
    );
    Ok(query.execute(db).await?.rows_affected() > 0)
}

pub async fn list_models(db: &Db) -> Result<Vec<Model>> {
    let query = query_as!(
        Model,
        r#"SELECT id, name, description, runtime, provider_model, thinking AS "thinking: _",
            default_thinking AS "default_thinking: _", is_default
        FROM models ORDER BY created_at, id"#
    );
    Ok(query.fetch_all(db).await?)
}

pub async fn lock_models(db: &Db) -> Result {
    query!("LOCK TABLE models IN SHARE ROW EXCLUSIVE MODE").execute(db).await?;
    Ok(())
}

pub async fn find_model(db: &Db, id: &str) -> Result<Option<Model>> {
    let query = query_as!(
        Model,
        r#"SELECT id, name, description, runtime, provider_model, thinking AS "thinking: _",
            default_thinking AS "default_thinking: _", is_default
        FROM models WHERE id = $1"#,
        id
    );
    Ok(query.fetch_optional(db).await?)
}

pub async fn exists_model(db: &Db, id: &str) -> Result<bool> {
    let query = query_scalar!(r#"SELECT EXISTS (SELECT 1 FROM models WHERE id = $1) AS "exists!""#, id);
    Ok(query.fetch_one(db).await?)
}

pub async fn exists_model_name(db: &Db, name: &str, besides: Option<&str>) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (
            SELECT 1 FROM models WHERE lower(name) = lower($1) AND id IS DISTINCT FROM $2
        ) AS "exists!""#,
        name,
        besides
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn exists_provider_model(db: &Db, runtime: &str, provider_model: &str) -> Result<bool> {
    let query = query_scalar!(
        r#"SELECT EXISTS (
            SELECT 1 FROM models WHERE runtime = $1 AND provider_model = $2
        ) AS "exists!""#,
        runtime,
        provider_model
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn create_model(db: &Db, id: &str, definition: &ModelDefinition) -> Result {
    let query = query!(
        "INSERT INTO models
            (id, name, description, runtime, provider_model, thinking, default_thinking, is_default,
            created_at, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7, NOT EXISTS (SELECT 1 FROM models WHERE is_default),
            clock_timestamp(), clock_timestamp())",
        id,
        definition.name,
        definition.description,
        definition.runtime,
        definition.provider_model,
        definition.thinking.as_ref().map(Json) as _,
        definition.default_thinking.as_ref().map(Json) as _
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_model(db: &Db, id: &str, definition: &ModelDefinition) -> Result {
    let query = query!(
        "UPDATE models
        SET name = $2, description = $3, runtime = $4, provider_model = $5, thinking = $6,
            default_thinking = $7, updated_at = now()
        WHERE id = $1",
        id,
        definition.name,
        definition.description,
        definition.runtime,
        definition.provider_model,
        definition.thinking.as_ref().map(Json) as _,
        definition.default_thinking.as_ref().map(Json) as _
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn update_default_model(db: &Db, id: &str) -> Result {
    query!("UPDATE models SET is_default = false WHERE is_default AND id <> $1", id).execute(db).await?;
    query!("UPDATE models SET is_default = true WHERE id = $1", id).execute(db).await?;
    Ok(())
}

pub async fn delete_model(db: &Db, id: &str) -> Result {
    query!("DELETE FROM models WHERE id = $1", id).execute(db).await?;
    Ok(())
}

pub async fn list_model_bots(db: &Db) -> Result<Vec<(String, String)>> {
    let query = query!(
        r#"SELECT model_id AS "model_id!", display_name FROM bots
        WHERE model_id IS NOT NULL ORDER BY display_name"#
    );
    let bots = query.fetch_all(db).await?.into_iter();
    Ok(bots.map(|bot| (bot.model_id, bot.display_name)).collect())
}
