use rust_decimal::Decimal;
use sqlx::types::Json;
use sqlx::{query, query_as, query_scalar};
use tanuki::Result;
use tanuki::db::Db;
use tanuki::schema::mcp::McpDeployment;

#[derive(Clone, Debug)]
pub struct StoredLimits {
    pub bots_per_person: Option<i32>,
    pub default_hourly_requests: Option<i32>,
    pub default_daily_usd: Option<Decimal>,
    pub daily_usd: Option<Decimal>,
}

pub async fn get_limits(db: &Db) -> Result<StoredLimits> {
    let query = query_as!(
        StoredLimits,
        "SELECT bots_per_person, default_hourly_requests, default_daily_usd, daily_usd FROM settings"
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn get_limits_for_update(db: &Db) -> Result<StoredLimits> {
    let query = query_as!(
        StoredLimits,
        "SELECT bots_per_person, default_hourly_requests, default_daily_usd, daily_usd FROM settings
        FOR UPDATE"
    );
    Ok(query.fetch_one(db).await?)
}

pub async fn update_limits(db: &Db, limits: &StoredLimits) -> Result {
    let query = query!(
        "UPDATE settings
        SET bots_per_person = $1, default_hourly_requests = $2, default_daily_usd = $3, daily_usd = $4",
        limits.bots_per_person,
        limits.default_hourly_requests,
        limits.default_daily_usd,
        limits.daily_usd,
    );
    query.execute(db).await?;
    Ok(())
}

pub async fn list_added_plugins(db: &Db) -> Result<Vec<String>> {
    Ok(query_scalar!("SELECT name FROM added_plugins ORDER BY name").fetch_all(db).await?)
}

pub async fn create_added_plugin(db: &Db, name: &str) -> Result<bool> {
    let query = query!("INSERT INTO added_plugins (name) VALUES ($1) ON CONFLICT DO NOTHING", name);
    Ok(query.execute(db).await?.rows_affected() > 0)
}

pub async fn delete_added_plugin(db: &Db, name: &str) -> Result<bool> {
    let query = query!("DELETE FROM added_plugins WHERE name = $1", name);
    Ok(query.execute(db).await?.rows_affected() > 0)
}

pub async fn list_added_mcp_servers(db: &Db) -> Result<Vec<McpDeployment>> {
    let query = query_scalar!(
        r#"SELECT deployment AS "deployment: Json<McpDeployment>" FROM added_mcp_servers ORDER BY name"#
    );
    Ok(query.fetch_all(db).await?.into_iter().map(|deployment| deployment.0).collect())
}

pub async fn create_added_mcp_server(db: &Db, deployment: &McpDeployment) -> Result<bool> {
    let query = query!(
        "INSERT INTO added_mcp_servers (name, deployment) VALUES ($1, $2) ON CONFLICT DO NOTHING",
        &*deployment.name,
        Json(deployment) as _,
    );
    Ok(query.execute(db).await?.rows_affected() > 0)
}

pub async fn update_added_mcp_server(db: &Db, deployment: &McpDeployment) -> Result<bool> {
    let query = query!(
        "UPDATE added_mcp_servers SET deployment = $2, updated_at = now() WHERE name = $1",
        &*deployment.name,
        Json(deployment) as _,
    );
    Ok(query.execute(db).await?.rows_affected() > 0)
}

pub async fn delete_added_mcp_server(db: &Db, name: &str) -> Result<bool> {
    let query = query!("DELETE FROM added_mcp_servers WHERE name = $1", name);
    Ok(query.execute(db).await?.rows_affected() > 0)
}
